use std::collections::{HashMap, HashSet, VecDeque};

use crate::ast::{BinaryOp, ParamMode};
use crate::borrowcheck::*;
use crate::span::{Diagnostic, Span};
use crate::types::*;

#[derive(Debug, Clone)]
pub struct MonoFn {
    pub c_name: String,
    pub orig_name: String,
    pub params: Vec<TypedParam>,
    pub ret_type: Type,
    pub body: CheckedBlock,
    pub param_end_drops: Vec<DropTarget>,
    pub drop_flag_vars: HashSet<VarId>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MonoSpawn {
    pub id: u32,
    pub c_name: String,
    pub captures: Vec<CheckedSpawnCapture>,
    pub ret_type: Type,
    pub body: CheckedBlock,
    pub capture_end_drops: Vec<DropTarget>,
    pub drop_flag_vars: HashSet<VarId>,
}

#[derive(Debug, Clone)]
pub struct MonoClosure {
    pub id: u32,
    pub c_name: String,
    pub fn_ty: Type,
    pub captures: Vec<CheckedClosureCapture>,
    pub params: Vec<TypedParam>,
    pub ret_type: Type,
    pub body: CheckedBlock,
    pub param_end_drops: Vec<DropTarget>,
    pub drop_flag_vars: HashSet<VarId>,
}

#[derive(Debug, Clone)]
pub struct MonoOwnedClosure {
    pub id: u32,
    pub c_name: String,
    pub fn_ty: Type,
    pub captures: Vec<CheckedOwnedClosureCapture>,
    pub params: Vec<TypedParam>,
    pub ret_type: Type,
    pub body: CheckedBlock,
    pub param_end_drops: Vec<DropTarget>,
    pub drop_flag_vars: HashSet<VarId>,
    pub clonable: bool,
}

#[derive(Debug, Clone)]
pub struct MonoTest {
    pub name: String,
    pub c_name: String,
}

#[derive(Debug, Clone)]
pub struct MonoProgram {
    pub env: TypeEnv,
    pub value_types: Vec<Type>,
    pub box_types: Vec<Type>,
    pub functions: Vec<MonoFn>,
    pub spawns: Vec<MonoSpawn>,
    pub closures: Vec<MonoClosure>,
    pub owned_closures: Vec<MonoOwnedClosure>,
    pub tests: Vec<MonoTest>,
    pub test_mode: bool,
}

pub fn mangle_type(ty: &Type) -> String {
    match ty {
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
        Type::Arena => "Arena".into(),
        Type::ArenaStr => "ArenaStr".into(),
        Type::ArenaMark => "ArenaMark".into(),
        Type::WaitGroup => "WaitGroup".into(),
        Type::Vec(inner) => format!("Vec__{}", mangle_type(inner)),
        Type::Slice(inner) => format!("Slice__{}", mangle_type(inner)),
        Type::Array(inner, len) => format!("Array__{}__{}", mangle_type(inner), len),
        Type::Box(inner) => format!("Box__{}", mangle_type(inner)),
        Type::Map(k, v) => format!("Map__{}__{}", mangle_type(k), mangle_type(v)),
        Type::Pool(inner) => format!("Pool__{}", mangle_type(inner)),
        Type::Handle(inner) => format!("Handle__{}", mangle_type(inner)),
        Type::ArenaRef(inner) => format!("ArenaRef__{}", mangle_type(inner)),
        Type::ArenaSlice(inner) => format!("ArenaSlice__{}", mangle_type(inner)),
        Type::Mutex(inner) => format!("Mutex__{}", mangle_type(inner)),
        Type::Thread(inner) => format!("Thread__{}", mangle_type(inner)),
        Type::Chan(inner) => format!("Chan__{}", mangle_type(inner)),
        Type::Fn { params, ret } | Type::OwnedFn { params, ret } => {
            let parts: Vec<String> = params
                .iter()
                .map(|(m, t)| {
                    let pfx = match m {
                        ParamMode::Owned => "O",
                        ParamMode::Ref => "R",
                        ParamMode::Mut => "M",
                    };
                    format!("{}_{}", pfx, mangle_type(t))
                })
                .collect();
            let prefix = if matches!(ty, Type::OwnedFn { .. }) {
                "OwnedFn"
            } else {
                "Fn"
            };
            format!("{}__{}__Ret__{}", prefix, parts.join("__"), mangle_type(ret))
        }
        Type::Adt { name, args } => {
            if args.is_empty() {
                name.clone()
            } else {
                let parts: Vec<String> = args.iter().map(mangle_type).collect();
                format!("{}__{}", name, parts.join("__"))
            }
        }
        Type::Param(p) => format!("Param_{}", p),
        Type::Var(id) => format!("Var_{}", id),
    }
}

pub fn c_type_name(ty: &Type) -> String {
    match ty {
        Type::Int => "int64_t".into(),
        Type::I8 => "int8_t".into(),
        Type::I16 => "int16_t".into(),
        Type::I32 => "int32_t".into(),
        Type::U8 => "uint8_t".into(),
        Type::U16 => "uint16_t".into(),
        Type::U32 => "uint32_t".into(),
        Type::U64 => "uint64_t".into(),
        Type::Float => "double".into(),
        Type::F32 => "float".into(),
        Type::Bool => "bool".into(),
        Type::Nil | Type::Never => "ElNil".into(),
        Type::String => "ElString".into(),
        Type::StrView => "ElStrView".into(),
        Type::Arena => "ElArena".into(),
        Type::ArenaStr => "ElArenaStr".into(),
        Type::ArenaMark => "ElArenaMark".into(),
        Type::WaitGroup => "ElWaitGroup".into(),
        Type::Vec(_)
        | Type::Slice(_)
        | Type::Array(_, _)
        | Type::Box(_)
        | Type::Map(_, _)
        | Type::Pool(_)
        | Type::Handle(_)
        | Type::ArenaRef(_)
        | Type::ArenaSlice(_)
        | Type::Mutex(_)
        | Type::Thread(_)
        | Type::Chan(_)
        | Type::Fn { .. }
        | Type::OwnedFn { .. }
        | Type::Adt { .. } => {
            format!("El_{}", mangle_type(ty))
        }
        Type::Param(_) | Type::Var(_) => unreachable!("unmonomorphized type in codegen"),
    }
}

pub fn mangle_fn_name(name: &str, type_args: &[Type]) -> String {
    let clean = name.replace('.', "_");
    if type_args.is_empty() {
        format!("el_fn_{}", clean)
    } else {
        let parts: Vec<String> = type_args.iter().map(mangle_type).collect();
        format!("el_fn_{}__{}", clean, parts.join("__"))
    }
}

pub fn monomorphize(module: &CheckedModule) -> Result<MonoProgram, Diagnostic> {
    let main_fn = module
        .functions
        .iter()
        .find(|f| f.name == "main")
        .ok_or_else(|| {
            Diagnostic::new(
                "program has no `main` function; add `pub fn main() -> Nil { ... }`",
                crate::span::Span::default(),
            )
        })?;
    if !main_fn.params.is_empty() {
        return Err(Diagnostic::new(
            "`main` function must take 0 parameters",
            main_fn.span,
        ));
    }
    monomorphize_roots(module, &[], &[("main".into(), vec![])], Vec::new(), false)
}

pub fn monomorphize_tests(
    module: &CheckedModule,
    include_imports: bool,
) -> Result<MonoProgram, Diagnostic> {
    let selected: Vec<&CheckedTest> = module
        .tests
        .iter()
        .filter(|t| t.is_root || include_imports)
        .collect();
    let extra_fns: Vec<&CheckedFn> = selected.iter().map(|t| &t.func).collect();
    let roots: Vec<(String, Vec<Type>)> = selected
        .iter()
        .map(|t| (t.func.name.clone(), Vec::new()))
        .collect();
    let tests: Vec<MonoTest> = selected
        .iter()
        .map(|t| MonoTest {
            name: t.name.clone(),
            c_name: mangle_fn_name(&t.func.name, &[]),
        })
        .collect();
    monomorphize_roots(module, &extra_fns, &roots, tests, true)
}

fn monomorphize_roots(
    module: &CheckedModule,
    extra_fns: &[&CheckedFn],
    roots: &[(String, Vec<Type>)],
    tests: Vec<MonoTest>,
    test_mode: bool,
) -> Result<MonoProgram, Diagnostic> {
    let mut fn_map: HashMap<String, &CheckedFn> = module
        .functions
        .iter()
        .map(|f| (f.name.clone(), f))
        .collect();
    for f in extra_fns {
        fn_map.insert(f.name.clone(), f);
    }

    let mut visited_fns: HashSet<(String, Vec<Type>)> = HashSet::new();
    let mut queue: VecDeque<(String, Vec<Type>)> = VecDeque::new();
    let mut mono_fns: Vec<MonoFn> = Vec::new();
    let mut spawns: Vec<MonoSpawn> = Vec::new();
    let mut next_spawn_id: u32 = 0;
    let mut closures: Vec<MonoClosure> = Vec::new();
    let mut next_closure_id: u32 = 0;
    let mut owned_closures: Vec<MonoOwnedClosure> = Vec::new();
    let mut next_owned_closure_id: u32 = 0;
    let mut seen_types: HashSet<Type> = HashSet::new();

    for (fname, type_args) in roots {
        let key = (fname.clone(), type_args.clone());
        if visited_fns.insert(key.clone()) {
            queue.push_back(key);
        }
    }

    while let Some((fname, type_args)) = queue.pop_front() {
        let f = fn_map.get(&fname).ok_or_else(|| {
            Diagnostic::new(
                format!("missing function `{}`", fname),
                crate::span::Span::default(),
            )
        })?;
        let sub: HashMap<String, Type> = f
            .type_params
            .iter()
            .cloned()
            .zip(type_args.iter().cloned())
            .collect();

        let params: Vec<TypedParam> = f
            .params
            .iter()
            .map(|p| TypedParam {
                id: p.id,
                name: p.name.clone(),
                mode: p.mode,
                ty: p.ty.substitute(&sub),
                span: p.span,
            })
            .collect();
        let ret_type = f.ret_type.substitute(&sub);
        let mut body = subst_block(&f.body, &sub);
        let param_end_drops = subst_drops(&f.param_end_drops, &sub);

        for p in &params {
            collect_type(&p.ty, &module.env, &mut seen_types);
        }
        collect_type(&ret_type, &module.env, &mut seen_types);
        collect_from_block(
            &mut body,
            &module.env,
            &mut seen_types,
            &mut visited_fns,
            &mut queue,
            &mut spawns,
            &mut next_spawn_id,
            &mut closures,
            &mut next_closure_id,
            &mut owned_closures,
            &mut next_owned_closure_id,
        );

        mono_fns.push(MonoFn {
            c_name: mangle_fn_name(&fname, &type_args),
            orig_name: fname,
            params,
            ret_type,
            body,
            param_end_drops,
            drop_flag_vars: f.drop_flag_vars.clone(),
            span: f.span,
        });
    }

    let mut box_types = Vec::new();
    let mut raw_value_types = Vec::new();
    for ty in &seen_types {
        match ty {
            Type::Box(inner) => box_types.push((**inner).clone()),
            Type::Vec(_)
            | Type::Slice(_)
            | Type::Array(_, _)
            | Type::Map(_, _)
            | Type::Pool(_)
            | Type::Handle(_)
            | Type::ArenaRef(_)
            | Type::ArenaSlice(_)
            | Type::Mutex(_)
            | Type::Thread(_)
            | Type::Chan(_)
            | Type::Fn { .. }
            | Type::OwnedFn { .. }
            | Type::Adt { .. } => {
                raw_value_types.push(ty.clone())
            }
            _ => {}
        }
    }
    box_types.sort_by_key(mangle_type);
    raw_value_types.sort_by_key(mangle_type);
    spawns.sort_by_key(|s| s.id);
    closures.sort_by_key(|c| c.id);
    owned_closures.sort_by_key(|c| c.id);

    validate_mono_program(
        &mono_fns,
        &spawns,
        &closures,
        &owned_closures,
        &seen_types,
        &module.env,
    )?;

    let value_types = topo_sort_value_types(&raw_value_types, &module.env);

    Ok(MonoProgram {
        env: module.env.clone(),
        value_types,
        box_types,
        functions: mono_fns,
        spawns,
        closures,
        owned_closures,
        tests,
        test_mode,
    })
}

fn validate_map_keys_in_type(ty: &Type, env: &TypeEnv, span: Span) -> Result<(), Diagnostic> {
    let mut visiting = HashSet::new();
    validate_map_keys_in_type_inner(ty, env, span, &mut visiting)
}

fn validate_map_keys_in_type_inner(
    ty: &Type,
    env: &TypeEnv,
    span: Span,
    visiting: &mut HashSet<Type>,
) -> Result<(), Diagnostic> {
    match ty {
        Type::Map(k, v) => {
            if !env.is_hashable_type(k) {
                return Err(Diagnostic::new(
                    format!("`Map` key type `{}` is not hashable", k.display()),
                    span,
                ));
            }
            validate_map_keys_in_type_inner(k, env, span, visiting)?;
            validate_map_keys_in_type_inner(v, env, span, visiting)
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
        | Type::Chan(inner) => validate_map_keys_in_type_inner(inner, env, span, visiting),
        Type::Fn { params, ret } | Type::OwnedFn { params, ret } => {
            for (_, pt) in params {
                validate_map_keys_in_type_inner(pt, env, span, visiting)?;
            }
            validate_map_keys_in_type_inner(ret, env, span, visiting)
        }
        Type::Adt { name, args } => {
            for a in args {
                validate_map_keys_in_type_inner(a, env, span, visiting)?;
            }
            if !visiting.insert(ty.clone()) {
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
                        validate_map_keys_in_type_inner(&cf, env, span, visiting)?;
                    }
                }
            }
            visiting.remove(ty);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_mono_drops(drops: &[DropTarget], env: &TypeEnv) -> Result<(), Diagnostic> {
    for d in drops {
        if let DropKind::Defer { expr, .. } = &d.kind {
            validate_mono_expr(expr, env)?;
        }
    }
    Ok(())
}

fn validate_mono_block(block: &CheckedBlock, env: &TypeEnv) -> Result<(), Diagnostic> {
    for s in &block.stmts {
        match s {
            CheckedStmt::Let { ty, value, span, .. } => {
                validate_map_keys_in_type(ty, env, *span)?;
                validate_mono_expr(value, env)?;
            }
            CheckedStmt::Assign { steps, value, span, .. } => {
                for step in steps {
                    if let CheckedPlaceStep::Index {
                        index,
                        container_ty,
                        elem_ty,
                        ..
                    } = step
                    {
                        validate_map_keys_in_type(container_ty, env, *span)?;
                        validate_map_keys_in_type(elem_ty, env, *span)?;
                        validate_mono_expr(index, env)?;
                    }
                }
                validate_mono_expr(value, env)?;
            }
            CheckedStmt::While { cond, body, .. } => {
                validate_mono_expr(cond, env)?;
                validate_mono_block(body, env)?;
            }
            CheckedStmt::ForRange { start, end, body, .. } => {
                validate_mono_expr(start, env)?;
                validate_mono_expr(end, env)?;
                validate_mono_block(body, env)?;
            }
            CheckedStmt::ForVec { iter, body, .. } => {
                validate_mono_expr(iter, env)?;
                validate_mono_block(body, env)?;
            }
            CheckedStmt::Expr { expr, .. } => validate_mono_expr(expr, env)?,
        }
    }
    if let Some(t) = &block.tail {
        validate_mono_expr(t, env)?;
    }
    validate_mono_drops(&block.end_drops, env)
}

fn validate_mono_expr(expr: &CheckedExpr, env: &TypeEnv) -> Result<(), Diagnostic> {
    validate_map_keys_in_type(&expr.ty, env, expr.span)?;
    match &expr.kind {
        CheckedExprKind::Unary { expr: inner, .. } => validate_mono_expr(inner, env),
        CheckedExprKind::Try {
            expr: inner,
            ret_type,
            early_drops,
            ..
        } => {
            validate_map_keys_in_type(ret_type, env, expr.span)?;
            validate_mono_expr(inner, env)?;
            validate_mono_drops(early_drops, env)
        }
        CheckedExprKind::Binary { op, lhs, rhs, .. } => {
            if matches!(op, BinaryOp::Eq | BinaryOp::NotEq) && !env.is_eq_type(&lhs.ty) {
                return Err(Diagnostic::new(
                    format!("`==` / `!=` is not supported for type `{}`", lhs.ty.display()),
                    expr.span,
                ));
            }
            validate_mono_expr(lhs, env)?;
            validate_mono_expr(rhs, env)
        }
        CheckedExprKind::Call { callee, args } => {
            if let Callee::Builtin {
                kind: BuiltinFn::AssertEq | BuiltinFn::AssertNe | BuiltinFn::VecContains,
                type_args,
            } = callee
            {
                if let Some(ty) = type_args.first() {
                    if !env.is_eq_type(ty) {
                        return Err(Diagnostic::new(
                            format!("`==` / `vec.contains` / `assert_eq` is not supported for type `{}`", ty.display()),
                            expr.span,
                        ));
                    }
                }
            }
            if let Callee::Builtin {
                kind:
                    BuiltinFn::MapNew
                    | BuiltinFn::MapSet
                    | BuiltinFn::MapHas
                    | BuiltinFn::MapGet
                    | BuiltinFn::MapGetClone
                    | BuiltinFn::MapRemove
                    | BuiltinFn::MapLen
                    | BuiltinFn::MapKeys
                    | BuiltinFn::MapValues
                    | BuiltinFn::MapEach
                    | BuiltinFn::MapUpdate,
                type_args,
            } = callee
            {
                if let Some(k) = type_args.first() {
                    if !env.is_hashable_type(k) {
                        return Err(Diagnostic::new(
                            format!("`Map` key type `{}` is not hashable", k.display()),
                            expr.span,
                        ));
                    }
                }
            }
            for a in args {
                validate_mono_expr(&a.expr, env)?;
            }
            Ok(())
        }
        CheckedExprKind::ArrayLit { elems, .. } => {
            for e in elems {
                validate_mono_expr(e, env)?;
            }
            Ok(())
        }
        CheckedExprKind::ArrayRepeat { value, .. } | CheckedExprKind::FieldAccess { target: value, .. } => {
            validate_mono_expr(value, env)
        }
        CheckedExprKind::Index { target, index, .. } => {
            validate_mono_expr(target, env)?;
            validate_mono_expr(index, env)
        }
        CheckedExprKind::Constructor { args, .. } => {
            for a in args {
                validate_mono_expr(a, env)?;
            }
            Ok(())
        }
        CheckedExprKind::Case {
            scrutinee, arms, ..
        } => {
            validate_mono_expr(scrutinee, env)?;
            for arm in arms {
                validate_mono_expr(&arm.body, env)?;
                validate_mono_drops(&arm.end_drops, env)?;
            }
            Ok(())
        }
        CheckedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            validate_mono_expr(cond, env)?;
            validate_mono_block(then_branch, env)?;
            if let Some(eb) = else_branch {
                validate_mono_expr(eb, env)?;
            }
            Ok(())
        }
        CheckedExprKind::Block(b) | CheckedExprKind::ThreadScope { body: b } => {
            validate_mono_block(b, env)
        }
        CheckedExprKind::Return { value, drops } => {
            if let Some(v) = value {
                validate_mono_expr(v, env)?;
            }
            validate_mono_drops(drops, env)
        }
        CheckedExprKind::OwnedClosure {
            captures,
            params,
            ret_type,
            body,
            param_end_drops,
            ..
        } => {
            for c in captures {
                validate_map_keys_in_type(&c.ty, env, c.span)?;
            }
            for p in params {
                validate_map_keys_in_type(&p.ty, env, p.span)?;
            }
            validate_map_keys_in_type(ret_type, env, body.span)?;
            validate_mono_block(body, env)?;
            validate_mono_drops(param_end_drops, env)
        }
        CheckedExprKind::OwnedClosureCall { callee, args, .. } => {
            validate_mono_expr(callee, env)?;
            for a in args {
                validate_mono_expr(&a.expr, env)?;
            }
            Ok(())
        }
        CheckedExprKind::Break { drops } | CheckedExprKind::Continue { drops } => {
            validate_mono_drops(drops, env)
        }
        _ => Ok(()),
    }
}

fn validate_mono_program(
    fns: &[MonoFn],
    spawns: &[MonoSpawn],
    closures: &[MonoClosure],
    owned_closures: &[MonoOwnedClosure],
    seen_types: &HashSet<Type>,
    env: &TypeEnv,
) -> Result<(), Diagnostic> {
    for f in fns {
        for p in &f.params {
            validate_map_keys_in_type(&p.ty, env, p.span)?;
        }
        validate_map_keys_in_type(&f.ret_type, env, f.span)?;
        validate_mono_block(&f.body, env)?;
        validate_mono_drops(&f.param_end_drops, env)?;
    }
    for sp in spawns {
        validate_mono_block(&sp.body, env)?;
        validate_mono_drops(&sp.capture_end_drops, env)?;
    }
    for cl in closures {
        for p in &cl.params {
            validate_map_keys_in_type(&p.ty, env, p.span)?;
        }
        validate_map_keys_in_type(&cl.ret_type, env, cl.body.span)?;
        validate_mono_block(&cl.body, env)?;
        validate_mono_drops(&cl.param_end_drops, env)?;
    }
    for oc in owned_closures {
        for c in &oc.captures {
            validate_map_keys_in_type(&c.ty, env, c.span)?;
        }
        for p in &oc.params {
            validate_map_keys_in_type(&p.ty, env, p.span)?;
        }
        validate_map_keys_in_type(&oc.ret_type, env, oc.body.span)?;
        validate_mono_block(&oc.body, env)?;
        validate_mono_drops(&oc.param_end_drops, env)?;
    }
    for ty in seen_types {
        if let Type::Map(k, _) = ty {
            if !env.is_hashable_type(k) {
                return Err(Diagnostic::new(
                    format!("`Map` key type `{}` is not hashable", k.display()),
                    Span::default(),
                ));
            }
        }
        if let Type::Mutex(inner) = ty {
            if env.contains_thread(inner) {
                return Err(Diagnostic::new(
                    format!(
                        "`Mutex` cannot hold values of type `{}` containing `Thread`",
                        inner.display()
                    ),
                    Span::default(),
                ));
            }
        }
        if let Type::ArenaRef(inner) | Type::ArenaSlice(inner) = ty {
            if env.contains_thread(inner) {
                return Err(Diagnostic::new(
                    format!(
                        "`Arena` cannot hold values of type `{}` containing `Thread`",
                        inner.display()
                    ),
                    Span::default(),
                ));
            }
        }
    }
    Ok(())
}

fn collect_type(ty: &Type, env: &TypeEnv, seen: &mut HashSet<Type>) {
    if !seen.insert(ty.clone()) {
        return;
    }
    match ty {
        Type::Vec(inner)
        | Type::Slice(inner)
        | Type::Array(inner, _)
        | Type::Box(inner)
        | Type::Handle(inner)
        | Type::ArenaRef(inner)
        | Type::Mutex(inner)
        | Type::Thread(inner)
        | Type::Chan(inner) => {
            collect_type(inner, env, seen)
        }
        Type::ArenaSlice(inner) => {
            collect_type(inner, env, seen);
            collect_type(&Type::Slice(inner.clone()), env, seen);
        }
        Type::Pool(inner) => {
            collect_type(inner, env, seen);
            collect_type(&Type::Handle(inner.clone()), env, seen);
        }
        Type::Map(k, v) => {
            collect_type(k, env, seen);
            collect_type(v, env, seen);
        }
        Type::Fn { params, ret } | Type::OwnedFn { params, ret } => {
            for (_, pty) in params {
                collect_type(pty, env, seen);
            }
            collect_type(ret, env, seen);
        }
        Type::Adt { name, args } => {
            for a in args {
                collect_type(a, env, seen);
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
                        collect_type(&f.substitute(&sub), env, seen);
                    }
                }
            }
        }
        _ => {}
    }
}

fn collect_from_drops(
    drops: &mut [DropTarget],
    env: &TypeEnv,
    seen: &mut HashSet<Type>,
    visited_fns: &mut HashSet<(String, Vec<Type>)>,
    queue: &mut VecDeque<(String, Vec<Type>)>,
    spawns: &mut Vec<MonoSpawn>,
    next_spawn_id: &mut u32,
    closures: &mut Vec<MonoClosure>,
    next_closure_id: &mut u32,
    owned_closures: &mut Vec<MonoOwnedClosure>,
    next_owned_closure_id: &mut u32,
) {
    for d in drops {
        if let DropKind::Defer { expr, .. } = &mut d.kind {
            collect_from_expr(
                expr,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
    }
}

fn collect_from_block(
    block: &mut CheckedBlock,
    env: &TypeEnv,
    seen: &mut HashSet<Type>,
    visited_fns: &mut HashSet<(String, Vec<Type>)>,
    queue: &mut VecDeque<(String, Vec<Type>)>,
    spawns: &mut Vec<MonoSpawn>,
    next_spawn_id: &mut u32,
    closures: &mut Vec<MonoClosure>,
    next_closure_id: &mut u32,
    owned_closures: &mut Vec<MonoOwnedClosure>,
    next_owned_closure_id: &mut u32,
) {
    collect_type(&block.ty, env, seen);
    for s in &mut block.stmts {
        match s {
            CheckedStmt::Let { ty, value, .. } => {
                collect_type(ty, env, seen);
                collect_from_expr(
                    value,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
            CheckedStmt::Assign { steps, value, .. } => {
                for step in steps {
                    match step {
                        CheckedPlaceStep::Field { field_ty, .. } => {
                            collect_type(field_ty, env, seen);
                        }
                        CheckedPlaceStep::Index {
                            index,
                            container_ty,
                            elem_ty,
                            ..
                        } => {
                            collect_type(container_ty, env, seen);
                            collect_type(elem_ty, env, seen);
                            collect_from_expr(
                                index,
                                env,
                                seen,
                                visited_fns,
                                queue,
                                spawns,
                                next_spawn_id,
                                closures,
                                next_closure_id,
                                owned_closures,
                                next_owned_closure_id,
                            );
                        }
                    }
                }
                collect_from_expr(
                    value,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
            CheckedStmt::While { cond, body, .. } => {
                collect_from_expr(
                    cond,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
                collect_from_block(
                    body,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
            CheckedStmt::ForRange {
                start, end, body, ..
            } => {
                collect_from_expr(
                    start,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
                collect_from_expr(
                    end,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
                collect_from_block(
                    body,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
            CheckedStmt::ForVec {
                elem_ty,
                iter,
                body,
                ..
            } => {
                collect_type(elem_ty, env, seen);
                collect_from_expr(
                    iter,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
                collect_from_block(
                    body,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
            CheckedStmt::Expr { expr, .. } => {
                collect_from_expr(
                    expr,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
        }
    }
    if let Some(t) = &mut block.tail {
        collect_from_expr(
            t,
            env,
            seen,
            visited_fns,
            queue,
            spawns,
            next_spawn_id,
            closures,
            next_closure_id,
            owned_closures,
            next_owned_closure_id,
        );
    }
    collect_from_drops(
        &mut block.end_drops,
        env,
        seen,
        visited_fns,
        queue,
        spawns,
        next_spawn_id,
        closures,
        next_closure_id,
        owned_closures,
        next_owned_closure_id,
    );
}

#[allow(clippy::too_many_arguments)]
fn collect_from_expr(
    expr: &mut CheckedExpr,
    env: &TypeEnv,
    seen: &mut HashSet<Type>,
    visited_fns: &mut HashSet<(String, Vec<Type>)>,
    queue: &mut VecDeque<(String, Vec<Type>)>,
    spawns: &mut Vec<MonoSpawn>,
    next_spawn_id: &mut u32,
    closures: &mut Vec<MonoClosure>,
    next_closure_id: &mut u32,
    owned_closures: &mut Vec<MonoOwnedClosure>,
    next_owned_closure_id: &mut u32,
) {
    collect_type(&expr.ty, env, seen);
    let expr_ty = expr.ty.clone();
    match &mut expr.kind {
        CheckedExprKind::Unary { expr: inner, .. } => {
            collect_from_expr(
                inner,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::Try {
            expr: inner,
            ret_type,
            early_drops,
            ..
        } => {
            collect_type(ret_type, env, seen);
            collect_from_expr(
                inner,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            collect_from_drops(
                early_drops,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::Binary { lhs, rhs, .. } => {
            collect_from_expr(
                lhs,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            collect_from_expr(
                rhs,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::Call { callee, args } => {
            for a in args {
                collect_from_expr(
                    &mut a.expr,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
                match a.view_coercion {
                    ViewCoercion::VecToSlice => {
                        let inner = match &a.expr.ty {
                            Type::Box(b) if a.deref_box => b.as_ref(),
                            other => other,
                        };
                        if let Type::Vec(elem) = inner {
                            collect_type(&Type::Slice(elem.clone()), env, seen);
                        }
                    }
                    ViewCoercion::ArrToSlice(_) => {
                        let inner = match &a.expr.ty {
                            Type::Box(b) if a.deref_box => b.as_ref(),
                            other => other,
                        };
                        if let Type::Array(elem, _) = inner {
                            collect_type(&Type::Slice(elem.clone()), env, seen);
                        }
                    }
                    ViewCoercion::None | ViewCoercion::StrToView => {}
                }
            }
            match callee {
                Callee::ClosureVar { .. } => {}
                Callee::User { name, type_args } => {
                    for ta in type_args.iter() {
                        collect_type(ta, env, seen);
                    }
                    let key = (name.clone(), type_args.clone());
                    if visited_fns.insert(key.clone()) {
                        queue.push_back(key);
                    }
                }
                Callee::Builtin { kind, type_args } => {
                    for ta in type_args.iter() {
                        collect_type(ta, env, seen);
                    }
                    if matches!(
                        kind,
                        BuiltinFn::VecNew
                            | BuiltinFn::VecWithCapacity
                            | BuiltinFn::VecPush
                            | BuiltinFn::VecWith
                            | BuiltinFn::VecPop
                            | BuiltinFn::VecLen
                            | BuiltinFn::VecGet
                            | BuiltinFn::VecGetClone
                            | BuiltinFn::VecSet
                            | BuiltinFn::VecClear
                            | BuiltinFn::VecReserve
                            | BuiltinFn::VecCapacity
                            | BuiltinFn::VecIsEmpty
                            | BuiltinFn::VecExtendSlice
                            | BuiltinFn::VecAppend
                            | BuiltinFn::VecReverse
                            | BuiltinFn::VecTruncate
                            | BuiltinFn::VecRemove
                            | BuiltinFn::VecSwapRemove
                            | BuiltinFn::VecInsert
                            | BuiltinFn::VecSortBy
                            | BuiltinFn::VecAsSlice
                            | BuiltinFn::VecSlice
                    ) && !type_args.is_empty()
                    {
                        let vty = Type::Vec(Box::new(type_args[0].clone()));
                        collect_type(&vty, env, seen);
                        if matches!(kind, BuiltinFn::VecSortBy) {
                            let cmp_ty = Type::Fn {
                                params: vec![
                                    (ParamMode::Ref, type_args[0].clone()),
                                    (ParamMode::Ref, type_args[0].clone()),
                                ],
                                ret: Box::new(Type::Int),
                            };
                            collect_type(&cmp_ty, env, seen);
                        }
                        if matches!(
                            kind,
                            BuiltinFn::VecPop | BuiltinFn::VecGet | BuiltinFn::VecGetClone
                        ) {
                            let oty = Type::Adt {
                                name: "Option".into(),
                                args: vec![type_args[0].clone()],
                            };
                            collect_type(&oty, env, seen);
                        }
                        if matches!(
                            kind,
                            BuiltinFn::VecAsSlice
                                | BuiltinFn::VecSlice
                                | BuiltinFn::VecExtendSlice
                        ) {
                            let sty = Type::Slice(Box::new(type_args[0].clone()));
                            collect_type(&sty, env, seen);
                        }
                    }
                    if matches!(kind, BuiltinFn::VecContains) && !type_args.is_empty() {
                        collect_type(&Type::Slice(Box::new(type_args[0].clone())), env, seen);
                    }
                    if matches!(
                        kind,
                        BuiltinFn::VecEach
                            | BuiltinFn::VecMap
                            | BuiltinFn::VecFilter
                            | BuiltinFn::VecFold
                            | BuiltinFn::VecAny
                            | BuiltinFn::VecAll
                            | BuiltinFn::VecFind
                            | BuiltinFn::VecFindIndex
                    ) && !type_args.is_empty()
                    {
                        let a_ty = type_args[0].clone();
                        collect_type(&Type::Slice(Box::new(a_ty.clone())), env, seen);
                        match kind {
                            BuiltinFn::VecEach => {
                                collect_type(
                                    &Type::Fn {
                                        params: vec![(ParamMode::Ref, a_ty)],
                                        ret: Box::new(Type::Nil),
                                    },
                                    env,
                                    seen,
                                );
                            }
                            BuiltinFn::VecMap if type_args.len() >= 2 => {
                                let b_ty = type_args[1].clone();
                                collect_type(&Type::Vec(Box::new(b_ty.clone())), env, seen);
                                collect_type(
                                    &Type::Fn {
                                        params: vec![(ParamMode::Ref, a_ty)],
                                        ret: Box::new(b_ty),
                                    },
                                    env,
                                    seen,
                                );
                            }
                            BuiltinFn::VecFilter => {
                                collect_type(&Type::Vec(Box::new(a_ty.clone())), env, seen);
                                collect_type(
                                    &Type::Fn {
                                        params: vec![(ParamMode::Ref, a_ty)],
                                        ret: Box::new(Type::Bool),
                                    },
                                    env,
                                    seen,
                                );
                            }
                            BuiltinFn::VecFold if type_args.len() >= 2 => {
                                let b_ty = type_args[1].clone();
                                collect_type(
                                    &Type::Fn {
                                        params: vec![
                                            (ParamMode::Owned, b_ty.clone()),
                                            (ParamMode::Ref, a_ty),
                                        ],
                                        ret: Box::new(b_ty),
                                    },
                                    env,
                                    seen,
                                );
                            }
                            BuiltinFn::VecAny | BuiltinFn::VecAll => {
                                collect_type(
                                    &Type::Fn {
                                        params: vec![(ParamMode::Ref, a_ty)],
                                        ret: Box::new(Type::Bool),
                                    },
                                    env,
                                    seen,
                                );
                            }
                            BuiltinFn::VecFind => {
                                collect_type(
                                    &Type::Adt {
                                        name: "Option".into(),
                                        args: vec![a_ty.clone()],
                                    },
                                    env,
                                    seen,
                                );
                                collect_type(
                                    &Type::Fn {
                                        params: vec![(ParamMode::Ref, a_ty)],
                                        ret: Box::new(Type::Bool),
                                    },
                                    env,
                                    seen,
                                );
                            }
                            BuiltinFn::VecFindIndex => {
                                collect_type(
                                    &Type::Adt {
                                        name: "Option".into(),
                                        args: vec![Type::Int],
                                    },
                                    env,
                                    seen,
                                );
                                collect_type(
                                    &Type::Fn {
                                        params: vec![(ParamMode::Ref, a_ty)],
                                        ret: Box::new(Type::Bool),
                                    },
                                    env,
                                    seen,
                                );
                            }
                            _ => {}
                        }
                    }
                    if matches!(kind, BuiltinFn::ArrAsSlice | BuiltinFn::ArrSlice)
                        && !type_args.is_empty()
                    {
                        if let Type::Array(elem, _) = &type_args[0] {
                            let sty = Type::Slice(elem.clone());
                            collect_type(&sty, env, seen);
                        }
                    }
                    if matches!(
                        kind,
                        BuiltinFn::SliceLen
                            | BuiltinFn::SliceIsEmpty
                            | BuiltinFn::SliceSub
                            | BuiltinFn::SliceGet
                            | BuiltinFn::SliceGetClone
                            | BuiltinFn::SliceToVec
                    ) && !type_args.is_empty()
                    {
                        let sty = Type::Slice(Box::new(type_args[0].clone()));
                        collect_type(&sty, env, seen);
                        if matches!(kind, BuiltinFn::SliceGet | BuiltinFn::SliceGetClone) {
                            let oty = Type::Adt {
                                name: "Option".into(),
                                args: vec![type_args[0].clone()],
                            };
                            collect_type(&oty, env, seen);
                        }
                        if matches!(kind, BuiltinFn::SliceToVec) {
                            let vty = Type::Vec(Box::new(type_args[0].clone()));
                            collect_type(&vty, env, seen);
                        }
                    }
                    if matches!(kind, BuiltinFn::BoxNew | BuiltinFn::BoxUnbox)
                        && !type_args.is_empty()
                    {
                        let bty = Type::Box(Box::new(type_args[0].clone()));
                        collect_type(&bty, env, seen);
                    }
                    if matches!(
                        kind,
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
                    ) && type_args.len() >= 2
                    {
                        let mty = Type::Map(
                            Box::new(type_args[0].clone()),
                            Box::new(type_args[1].clone()),
                        );
                        collect_type(&mty, env, seen);
                        if matches!(
                            kind,
                            BuiltinFn::MapGet | BuiltinFn::MapGetClone | BuiltinFn::MapRemove
                        ) {
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![type_args[1].clone()],
                                },
                                env,
                                seen,
                            );
                        }
                        if matches!(kind, BuiltinFn::MapKeys) {
                            collect_type(&Type::Vec(Box::new(type_args[0].clone())), env, seen);
                        }
                        if matches!(kind, BuiltinFn::MapValues) {
                            collect_type(&Type::Vec(Box::new(type_args[1].clone())), env, seen);
                        }
                        if matches!(kind, BuiltinFn::MapEach) {
                            collect_type(
                                &Type::Fn {
                                    params: vec![
                                        (ParamMode::Ref, type_args[0].clone()),
                                        (ParamMode::Ref, type_args[1].clone()),
                                    ],
                                    ret: Box::new(Type::Nil),
                                },
                                env,
                                seen,
                            );
                        }
                        if matches!(kind, BuiltinFn::MapUpdate) {
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, type_args[1].clone())],
                                    ret: Box::new(type_args[1].clone()),
                                },
                                env,
                                seen,
                            );
                        }
                    }
                    if matches!(
                        kind,
                        BuiltinFn::PoolNew
                            | BuiltinFn::PoolWithCapacity
                            | BuiltinFn::PoolInsert
                            | BuiltinFn::PoolRemove
                            | BuiltinFn::PoolContains
                            | BuiltinFn::PoolGet
                            | BuiltinFn::PoolGetClone
                            | BuiltinFn::PoolSet
                            | BuiltinFn::PoolLen
                            | BuiltinFn::PoolIsEmpty
                            | BuiltinFn::PoolHandles
                            | BuiltinFn::PoolClear
                    ) && !type_args.is_empty()
                    {
                        let pty = Type::Pool(Box::new(type_args[0].clone()));
                        collect_type(&pty, env, seen);
                        if matches!(
                            kind,
                            BuiltinFn::PoolGet | BuiltinFn::PoolGetClone | BuiltinFn::PoolRemove
                        ) {
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![type_args[0].clone()],
                                },
                                env,
                                seen,
                            );
                        }
                        if matches!(kind, BuiltinFn::PoolHandles) {
                            let hty = Type::Handle(Box::new(type_args[0].clone()));
                            collect_type(&Type::Vec(Box::new(hty)), env, seen);
                        }
                    }
                    match kind {
                        BuiltinFn::ArenaAlloc
                        | BuiltinFn::ArenaTryAlloc
                        | BuiltinFn::ArenaGet
                        | BuiltinFn::ArenaGetClone
                        | BuiltinFn::ArenaSet
                        | BuiltinFn::ArenaContains
                            if !type_args.is_empty() =>
                        {
                            let rty = Type::ArenaRef(Box::new(type_args[0].clone()));
                            collect_type(&rty, env, seen);
                            if matches!(kind, BuiltinFn::ArenaTryAlloc) {
                                collect_type(
                                    &Type::Adt {
                                        name: "Option".into(),
                                        args: vec![rty],
                                    },
                                    env,
                                    seen,
                                );
                            }
                            if matches!(kind, BuiltinFn::ArenaGet | BuiltinFn::ArenaGetClone) {
                                collect_type(
                                    &Type::Adt {
                                        name: "Option".into(),
                                        args: vec![type_args[0].clone()],
                                    },
                                    env,
                                    seen,
                                );
                            }
                        }
                        BuiltinFn::ArenaAllocSlice
                        | BuiltinFn::ArenaTryAllocSlice
                        | BuiltinFn::ArenaAllocRepeat
                        | BuiltinFn::ArenaTryAllocRepeat
                        | BuiltinFn::ArenaSlice
                        | BuiltinFn::ArenaSliceLen
                        | BuiltinFn::ArenaSliceGet
                        | BuiltinFn::ArenaSliceGetClone
                        | BuiltinFn::ArenaSliceSet
                            if !type_args.is_empty() =>
                        {
                            let asty = Type::ArenaSlice(Box::new(type_args[0].clone()));
                            collect_type(&asty, env, seen);
                            if matches!(
                                kind,
                                BuiltinFn::ArenaTryAllocSlice | BuiltinFn::ArenaTryAllocRepeat
                            ) {
                                collect_type(
                                    &Type::Adt {
                                        name: "Option".into(),
                                        args: vec![asty],
                                    },
                                    env,
                                    seen,
                                );
                            }
                            if matches!(
                                kind,
                                BuiltinFn::ArenaSliceGet | BuiltinFn::ArenaSliceGetClone
                            ) {
                                collect_type(
                                    &Type::Adt {
                                        name: "Option".into(),
                                        args: vec![type_args[0].clone()],
                                    },
                                    env,
                                    seen,
                                );
                            }
                        }
                        BuiltinFn::ArenaTryAllocStr => {
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![Type::ArenaStr],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ArenaScope if !type_args.is_empty() => {
                            let fn_ty = Type::Fn {
                                params: vec![(ParamMode::Mut, Type::Arena)],
                                ret: Box::new(type_args[0].clone()),
                            };
                            collect_type(&fn_ty, env, seen);
                        }
                        BuiltinFn::StrEachSplit | BuiltinFn::StrEachLine => {
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, Type::StrView)],
                                    ret: Box::new(Type::Nil),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::StrByteAt
                        | BuiltinFn::StrFindByte
                        | BuiltinFn::StrFindSub
                        | BuiltinFn::StrRfindByte
                        | BuiltinFn::StrRfindSub => {
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![Type::Int],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::IntParse | BuiltinFn::IntParseHex | BuiltinFn::IntParseRadix => {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![Type::Int, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::U64Parse | BuiltinFn::U64ParseHex | BuiltinFn::U64ParseRadix => {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![Type::U64, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::StrJoin => {
                            collect_type(&Type::Slice(Box::new(Type::String)), env, seen);
                        }
                        BuiltinFn::IoReadLine | BuiltinFn::OsEnvGet => {
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OsExec => {
                            collect_type(&Type::Slice(Box::new(Type::String)), env, seen);
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![Type::Int, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OsExecCapture => {
                            collect_type(&Type::Slice(Box::new(Type::String)), env, seen);
                            let cmd_out = Type::Adt {
                                name: "CmdOutput".into(),
                                args: vec![],
                            };
                            collect_type(&cmd_out, env, seen);
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![cmd_out, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OptionIsSome
                        | BuiltinFn::OptionIsNone
                        | BuiltinFn::OptionTake
                        | BuiltinFn::OptionUnwrapOr
                            if !type_args.is_empty() =>
                        {
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![type_args[0].clone()],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OptionMap if type_args.len() >= 2 => {
                            let a_ty = type_args[0].clone();
                            let b_ty = type_args[1].clone();
                            collect_type(&Type::Adt { name: "Option".into(), args: vec![a_ty.clone()] }, env, seen);
                            collect_type(&Type::Adt { name: "Option".into(), args: vec![b_ty.clone()] }, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, a_ty)],
                                    ret: Box::new(b_ty),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OptionAndThen if type_args.len() >= 2 => {
                            let a_ty = type_args[0].clone();
                            let b_ty = type_args[1].clone();
                            let opt_b = Type::Adt { name: "Option".into(), args: vec![b_ty] };
                            collect_type(&Type::Adt { name: "Option".into(), args: vec![a_ty.clone()] }, env, seen);
                            collect_type(&opt_b, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, a_ty)],
                                    ret: Box::new(opt_b),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OptionOrElse if !type_args.is_empty() => {
                            let opt_a = Type::Adt { name: "Option".into(), args: vec![type_args[0].clone()] };
                            collect_type(&opt_a, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![],
                                    ret: Box::new(opt_a.clone()),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OptionUnwrapOrElse if !type_args.is_empty() => {
                            let a_ty = type_args[0].clone();
                            collect_type(&Type::Adt { name: "Option".into(), args: vec![a_ty.clone()] }, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![],
                                    ret: Box::new(a_ty),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::OptionOkOr if type_args.len() >= 2 => {
                            let a_ty = type_args[0].clone();
                            let e_ty = type_args[1].clone();
                            collect_type(&Type::Adt { name: "Option".into(), args: vec![a_ty.clone()] }, env, seen);
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![a_ty, e_ty] }, env, seen);
                        }
                        BuiltinFn::OptionOkOrElse if type_args.len() >= 2 => {
                            let a_ty = type_args[0].clone();
                            let e_ty = type_args[1].clone();
                            collect_type(&Type::Adt { name: "Option".into(), args: vec![a_ty.clone()] }, env, seen);
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![a_ty, e_ty.clone()] }, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![],
                                    ret: Box::new(e_ty),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ResultIsOk
                        | BuiltinFn::ResultIsErr
                        | BuiltinFn::ResultUnwrapOr
                            if type_args.len() >= 2 =>
                        {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![type_args[0].clone(), type_args[1].clone()],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ResultOk if type_args.len() >= 2 => {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![type_args[0].clone(), type_args[1].clone()],
                                },
                                env,
                                seen,
                            );
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![type_args[0].clone()],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ResultErr if type_args.len() >= 2 => {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![type_args[0].clone(), type_args[1].clone()],
                                },
                                env,
                                seen,
                            );
                            collect_type(
                                &Type::Adt {
                                    name: "Option".into(),
                                    args: vec![type_args[1].clone()],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ResultMap if type_args.len() >= 3 => {
                            let ok_ty = type_args[0].clone();
                            let err_ty = type_args[1].clone();
                            let b_ty = type_args[2].clone();
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![ok_ty.clone(), err_ty.clone()] }, env, seen);
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![b_ty.clone(), err_ty] }, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, ok_ty)],
                                    ret: Box::new(b_ty),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ResultMapErr if type_args.len() >= 3 => {
                            let ok_ty = type_args[0].clone();
                            let err_ty = type_args[1].clone();
                            let e2_ty = type_args[2].clone();
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![ok_ty.clone(), err_ty.clone()] }, env, seen);
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![ok_ty, e2_ty.clone()] }, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, err_ty)],
                                    ret: Box::new(e2_ty),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ResultAndThen if type_args.len() >= 3 => {
                            let ok_ty = type_args[0].clone();
                            let err_ty = type_args[1].clone();
                            let b_ty = type_args[2].clone();
                            let res_b = Type::Adt { name: "Result".into(), args: vec![b_ty, err_ty.clone()] };
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![ok_ty.clone(), err_ty] }, env, seen);
                            collect_type(&res_b, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, ok_ty)],
                                    ret: Box::new(res_b),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ResultUnwrapOrElse if type_args.len() >= 2 => {
                            let ok_ty = type_args[0].clone();
                            let err_ty = type_args[1].clone();
                            collect_type(&Type::Adt { name: "Result".into(), args: vec![ok_ty.clone(), err_ty.clone()] }, env, seen);
                            collect_type(
                                &Type::Fn {
                                    params: vec![(ParamMode::Owned, err_ty)],
                                    ret: Box::new(ok_ty),
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::FloatParse => {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![Type::Float, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::FsReadFile
                        | BuiltinFn::IoReadAllStdin
                        | BuiltinFn::FsCanonicalize
                        | BuiltinFn::OsCwd => {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![Type::String, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::FsWriteFile
                        | BuiltinFn::FsReadFileInto
                        | BuiltinFn::FsMkdir
                        | BuiltinFn::FsMkdirAll
                        | BuiltinFn::FsRemove
                        | BuiltinFn::FsRemoveAll
                        | BuiltinFn::FsRename
                        | BuiltinFn::FsAppendFile => {
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![Type::Nil, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::ThreadJoin if !type_args.is_empty() => {
                            let tty = Type::Thread(Box::new(type_args[0].clone()));
                            collect_type(&tty, env, seen);
                        }
                        BuiltinFn::ChanNew
                        | BuiltinFn::ChanUnbounded
                        | BuiltinFn::ChanSend
                        | BuiltinFn::ChanRecv
                        | BuiltinFn::ChanClose
                            if !type_args.is_empty() =>
                        {
                            let cty = Type::Chan(Box::new(type_args[0].clone()));
                            collect_type(&cty, env, seen);
                            if matches!(kind, BuiltinFn::ChanRecv) {
                                collect_type(
                                    &Type::Adt {
                                        name: "Option".into(),
                                        args: vec![type_args[0].clone()],
                                    },
                                    env,
                                    seen,
                                );
                            }
                        }
                        BuiltinFn::MutexNew
                        | BuiltinFn::MutexWith
                        | BuiltinFn::MutexTryWith
                        | BuiltinFn::MutexGet
                        | BuiltinFn::MutexGetClone
                        | BuiltinFn::MutexSet
                        | BuiltinFn::MutexReplace
                            if !type_args.is_empty() =>
                        {
                            let mty = Type::Mutex(Box::new(type_args[0].clone()));
                            collect_type(&mty, env, seen);
                            if matches!(kind, BuiltinFn::MutexWith | BuiltinFn::MutexTryWith)
                                && type_args.len() >= 2
                            {
                                let fn_ty = Type::Fn {
                                    params: vec![(ParamMode::Mut, type_args[0].clone())],
                                    ret: Box::new(type_args[1].clone()),
                                };
                                collect_type(&fn_ty, env, seen);
                                if matches!(kind, BuiltinFn::MutexTryWith) {
                                    collect_type(
                                        &Type::Adt {
                                            name: "Option".into(),
                                            args: vec![type_args[1].clone()],
                                        },
                                        env,
                                        seen,
                                    );
                                }
                            }
                        }
                        BuiltinFn::StrSplit | BuiltinFn::StrLines => {
                            collect_type(&Type::Vec(Box::new(Type::String)), env, seen);
                        }
                        BuiltinFn::OsArgs => {
                            collect_type(&Type::Vec(Box::new(Type::String)), env, seen);
                        }
                        BuiltinFn::FsListDir => {
                            let vec_s = Type::Vec(Box::new(Type::String));
                            collect_type(&vec_s, env, seen);
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![vec_s, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        BuiltinFn::FsReadDir => {
                            let dir_ent = Type::Adt {
                                name: "DirEntry".into(),
                                args: vec![],
                            };
                            let vec_de = Type::Vec(Box::new(dir_ent));
                            collect_type(&vec_de, env, seen);
                            collect_type(
                                &Type::Adt {
                                    name: "Result".into(),
                                    args: vec![vec_de, Type::String],
                                },
                                env,
                                seen,
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
        CheckedExprKind::ArrayLit { elem_ty, elems } => {
            collect_type(elem_ty, env, seen);
            for e in elems {
                collect_from_expr(
                    e,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
        }
        CheckedExprKind::ArrayRepeat { elem_ty, value, .. } => {
            collect_type(elem_ty, env, seen);
            collect_from_expr(
                value,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::Index { target, index, .. } => {
            collect_from_expr(
                target,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            collect_from_expr(
                index,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::FieldAccess { target, .. } => {
            collect_from_expr(
                target,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::Constructor { args, .. } => {
            for a in args {
                collect_from_expr(
                    a,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
        }
        CheckedExprKind::Case {
            scrutinee, arms, ..
        } => {
            collect_from_expr(
                scrutinee,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            for arm in arms {
                collect_from_pattern(&arm.pattern, env, seen);
                collect_from_expr(
                    &mut arm.body,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
                collect_from_drops(
                    &mut arm.end_drops,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
        }
        CheckedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_from_expr(
                cond,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            collect_from_block(
                then_branch,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            if let Some(eb) = else_branch {
                collect_from_expr(
                    eb,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
        }
        CheckedExprKind::Block(b) | CheckedExprKind::ThreadScope { body: b } => {
            collect_from_block(
                b,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::Spawn {
            mono_id,
            captures,
            body,
            capture_end_drops,
            drop_flag_vars,
        } => {
            let id = *next_spawn_id;
            *next_spawn_id += 1;
            *mono_id = id;
            let ret_type = match expr_ty {
                Type::Thread(inner) => *inner,
                other => other,
            };
            for c in captures.iter() {
                collect_type(&c.ty, env, seen);
            }
            collect_type(&ret_type, env, seen);
            collect_from_block(
                body,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            spawns.push(MonoSpawn {
                id,
                c_name: format!("el_spawn_{}", id),
                captures: captures.clone(),
                ret_type,
                body: body.clone(),
                capture_end_drops: capture_end_drops.clone(),
                drop_flag_vars: drop_flag_vars.clone(),
            });
        }
        CheckedExprKind::Closure {
            mono_id,
            captures,
            params,
            ret_type,
            body,
            param_end_drops,
            drop_flag_vars,
        } => {
            let id = *next_closure_id;
            *next_closure_id += 1;
            *mono_id = id;
            for c in captures.iter() {
                collect_type(&c.ty, env, seen);
            }
            for p in params.iter() {
                collect_type(&p.ty, env, seen);
            }
            collect_type(ret_type, env, seen);
            collect_from_block(
                body,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            closures.push(MonoClosure {
                id,
                c_name: format!("el_clos_{}", id),
                fn_ty: expr_ty,
                captures: captures.clone(),
                params: params.clone(),
                ret_type: ret_type.clone(),
                body: body.clone(),
                param_end_drops: param_end_drops.clone(),
                drop_flag_vars: drop_flag_vars.clone(),
            });
        }
        CheckedExprKind::OwnedClosure {
            mono_id,
            captures,
            params,
            ret_type,
            body,
            param_end_drops,
            drop_flag_vars,
        } => {
            let id = *next_owned_closure_id;
            *next_owned_closure_id += 1;
            *mono_id = id;
            for c in captures.iter() {
                collect_type(&c.ty, env, seen);
            }
            for p in params.iter() {
                collect_type(&p.ty, env, seen);
            }
            collect_type(ret_type, env, seen);
            collect_from_drops(
                param_end_drops,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            collect_from_block(
                body,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            let clonable = captures
                .iter()
                .all(|c| !env.contains_thread(&c.ty) && !env.contains_arena(&c.ty));
            owned_closures.push(MonoOwnedClosure {
                id,
                c_name: format!("el_owned_closure_{}", id),
                fn_ty: expr_ty,
                captures: captures.clone(),
                params: params.clone(),
                ret_type: ret_type.clone(),
                body: body.clone(),
                param_end_drops: param_end_drops.clone(),
                drop_flag_vars: drop_flag_vars.clone(),
                clonable,
            });
        }
        CheckedExprKind::OwnedClosureCall { callee, args, .. } => {
            collect_from_expr(
                callee,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
            for a in args {
                collect_type(&a.expr.ty, env, seen);
                collect_from_expr(
                    &mut a.expr,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
                match a.view_coercion {
                    ViewCoercion::VecToSlice => {
                        let inner = match &a.expr.ty {
                            Type::Box(b) if a.deref_box => b.as_ref(),
                            other => other,
                        };
                        if let Type::Vec(elem) = inner {
                            collect_type(&Type::Slice(elem.clone()), env, seen);
                        }
                    }
                    ViewCoercion::ArrToSlice(_) => {
                        let inner = match &a.expr.ty {
                            Type::Box(b) if a.deref_box => b.as_ref(),
                            other => other,
                        };
                        if let Type::Array(elem, _) = inner {
                            collect_type(&Type::Slice(elem.clone()), env, seen);
                        }
                    }
                    ViewCoercion::None | ViewCoercion::StrToView => {}
                }
            }
        }
        CheckedExprKind::Break { drops } | CheckedExprKind::Continue { drops } => {
            collect_from_drops(
                drops,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        CheckedExprKind::Return { value, drops } => {
            if let Some(v) = value {
                collect_from_expr(
                    v,
                    env,
                    seen,
                    visited_fns,
                    queue,
                    spawns,
                    next_spawn_id,
                    closures,
                    next_closure_id,
                    owned_closures,
                    next_owned_closure_id,
                );
            }
            collect_from_drops(
                drops,
                env,
                seen,
                visited_fns,
                queue,
                spawns,
                next_spawn_id,
                closures,
                next_closure_id,
                owned_closures,
                next_owned_closure_id,
            );
        }
        _ => {}
    }
}

fn collect_from_pattern(pat: &CheckedPattern, env: &TypeEnv, seen: &mut HashSet<Type>) {
    collect_type(&pat.ty, env, seen);
    match &pat.kind {
        CheckedPatternKind::Constructor { args, .. } => {
            for a in args {
                collect_from_pattern(a, env, seen);
            }
        }
        CheckedPatternKind::Or(alts) => {
            for alt in alts {
                collect_from_pattern(alt, env, seen);
            }
        }
        _ => {}
    }
}

fn topo_sort_value_types(types: &[Type], env: &TypeEnv) -> Vec<Type> {
    let mut state: HashMap<Type, u8> = HashMap::new();
    let mut order = Vec::new();
    for ty in types {
        topo_visit(ty, types, env, &mut state, &mut order);
    }
    order
}

fn topo_visit(
    ty: &Type,
    all: &[Type],
    env: &TypeEnv,
    state: &mut HashMap<Type, u8>,
    order: &mut Vec<Type>,
) {
    if state.get(ty).copied().unwrap_or(0) != 0 {
        return;
    }
    state.insert(ty.clone(), 1);
    match ty {
        Type::Vec(_) | Type::Map(_, _) | Type::Pool(_) | Type::Handle(_) | Type::ArenaRef(_) | Type::ArenaSlice(_) | Type::Mutex(_) | Type::Thread(_) | Type::Chan(_) | Type::Fn { .. } | Type::OwnedFn { .. } => {}
        Type::Slice(elem) => {
            if matches!(
                elem.as_ref(),
                Type::Vec(_)
                    | Type::Slice(_)
                    | Type::Array(_, _)
                    | Type::Map(_, _)
                    | Type::Pool(_)
                    | Type::Handle(_)
                    | Type::ArenaRef(_)
                    | Type::ArenaSlice(_)
                    | Type::Mutex(_)
                    | Type::Thread(_)
                    | Type::Chan(_)
                    | Type::Fn { .. }
                    | Type::OwnedFn { .. }
                    | Type::Adt { .. }
            ) && all.contains(elem)
            {
                topo_visit(elem, all, env, state, order);
            }
        }
        Type::Array(elem, _) => {
            if matches!(
                elem.as_ref(),
                Type::Vec(_)
                    | Type::Slice(_)
                    | Type::Array(_, _)
                    | Type::Map(_, _)
                    | Type::Pool(_)
                    | Type::Handle(_)
                    | Type::ArenaRef(_)
                    | Type::ArenaSlice(_)
                    | Type::Mutex(_)
                    | Type::Thread(_)
                    | Type::Chan(_)
                    | Type::Fn { .. }
                    | Type::OwnedFn { .. }
                    | Type::Adt { .. }
            ) && all.contains(elem)
            {
                topo_visit(elem, all, env, state, order);
            }
        }
        Type::Adt { name, args } => {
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
                        if matches!(
                            cf,
                            Type::Vec(_)
                                | Type::Slice(_)
                                | Type::Array(_, _)
                                | Type::Map(_, _)
                                | Type::Pool(_)
                                | Type::Handle(_)
                                | Type::ArenaRef(_)
                                | Type::ArenaSlice(_)
                                | Type::Mutex(_)
                                | Type::Thread(_)
                                | Type::Chan(_)
                                | Type::Fn { .. }
                                | Type::OwnedFn { .. }
                                | Type::Adt { .. }
                        ) && all.contains(&cf)
                        {
                            topo_visit(&cf, all, env, state, order);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    state.insert(ty.clone(), 2);
    order.push(ty.clone());
}

fn subst_drops(drops: &[DropTarget], sub: &HashMap<String, Type>) -> Vec<DropTarget> {
    drops
        .iter()
        .map(|d| DropTarget {
            id: d.id,
            ty: d.ty.substitute(sub),
            kind: match &d.kind {
                DropKind::Var => DropKind::Var,
                DropKind::OwnedVecSlice { idx_id, elem_ty } => DropKind::OwnedVecSlice {
                    idx_id: *idx_id,
                    elem_ty: elem_ty.substitute(sub),
                },
                DropKind::Defer { expr, drop_result } => DropKind::Defer {
                    expr: Box::new(subst_expr(expr, sub)),
                    drop_result: *drop_result,
                },
            },
        })
        .collect()
}

fn subst_block(block: &CheckedBlock, sub: &HashMap<String, Type>) -> CheckedBlock {
    CheckedBlock {
        stmts: block.stmts.iter().map(|s| subst_stmt(s, sub)).collect(),
        tail: block.tail.as_ref().map(|t| Box::new(subst_expr(t, sub))),
        end_drops: subst_drops(&block.end_drops, sub),
        ty: block.ty.substitute(sub),
        span: block.span,
    }
}

fn subst_stmt(stmt: &CheckedStmt, sub: &HashMap<String, Type>) -> CheckedStmt {
    match stmt {
        CheckedStmt::Let {
            id,
            name,
            mutable,
            ty,
            value,
            span,
        } => CheckedStmt::Let {
            id: *id,
            name: name.clone(),
            mutable: *mutable,
            ty: ty.substitute(sub),
            value: subst_expr(value, sub),
            span: *span,
        },
        CheckedStmt::Assign {
            target_id,
            target_name,
            root_mode,
            steps,
            value,
            pre_drop,
            pre_drop_field,
            map_assign,
            span,
        } => CheckedStmt::Assign {
            target_id: *target_id,
            target_name: target_name.clone(),
            root_mode: *root_mode,
            steps: steps
                .iter()
                .map(|s| match s {
                    CheckedPlaceStep::Field {
                        field_idx,
                        field_name,
                        field_ty,
                    } => CheckedPlaceStep::Field {
                        field_idx: *field_idx,
                        field_name: field_name.clone(),
                        field_ty: field_ty.substitute(sub),
                    },
                    CheckedPlaceStep::Index {
                        index,
                        index_borrow,
                        index_drop_temp,
                        kind,
                        container_ty,
                        elem_ty,
                    } => CheckedPlaceStep::Index {
                        index: Box::new(subst_expr(index, sub)),
                        index_borrow: *index_borrow,
                        index_drop_temp: *index_drop_temp,
                        kind: *kind,
                        container_ty: container_ty.substitute(sub),
                        elem_ty: elem_ty.substitute(sub),
                    },
                })
                .collect(),
            value: subst_expr(value, sub),
            pre_drop: pre_drop.as_ref().map(|d| DropTarget {
                id: d.id,
                ty: d.ty.substitute(sub),
                kind: DropKind::Var,
            }),
            pre_drop_field: pre_drop_field.as_ref().map(|t| t.substitute(sub)),
            map_assign: *map_assign,
            span: *span,
        },
        CheckedStmt::While { cond, body, span } => CheckedStmt::While {
            cond: subst_expr(cond, sub),
            body: subst_block(body, sub),
            span: *span,
        },
        CheckedStmt::ForRange {
            var_id,
            var_name,
            start,
            end,
            inclusive,
            body,
            span,
        } => CheckedStmt::ForRange {
            var_id: *var_id,
            var_name: var_name.clone(),
            start: subst_expr(start, sub),
            end: subst_expr(end, sub),
            inclusive: *inclusive,
            body: subst_block(body, sub),
            span: *span,
        },
        CheckedStmt::ForVec {
            var_id,
            var_name,
            var_mode,
            elem_ty,
            iter,
            borrowed,
            iter_kind,
            iter_id,
            idx_id,
            body,
            item_end_drops,
            outer_drops,
            span,
        } => CheckedStmt::ForVec {
            var_id: *var_id,
            var_name: var_name.clone(),
            var_mode: *var_mode,
            elem_ty: elem_ty.substitute(sub),
            iter: subst_expr(iter, sub),
            borrowed: *borrowed,
            iter_kind: *iter_kind,
            iter_id: *iter_id,
            idx_id: *idx_id,
            body: subst_block(body, sub),
            item_end_drops: subst_drops(item_end_drops, sub),
            outer_drops: subst_drops(outer_drops, sub),
            span: *span,
        },
        CheckedStmt::Expr { expr, drop_result } => CheckedStmt::Expr {
            expr: subst_expr(expr, sub),
            drop_result: *drop_result,
        },
    }
}

fn subst_expr(expr: &CheckedExpr, sub: &HashMap<String, Type>) -> CheckedExpr {
    let kind = match &expr.kind {
        CheckedExprKind::Int(v) => CheckedExprKind::Int(*v),
        CheckedExprKind::Float(v) => CheckedExprKind::Float(*v),
        CheckedExprKind::Bool(v) => CheckedExprKind::Bool(*v),
        CheckedExprKind::Nil => CheckedExprKind::Nil,
        CheckedExprKind::String(s) => CheckedExprKind::String(s.clone()),
        CheckedExprKind::StrViewLit(s) => CheckedExprKind::StrViewLit(s.clone()),
        CheckedExprKind::ArrayLit { elem_ty, elems } => CheckedExprKind::ArrayLit {
            elem_ty: elem_ty.substitute(sub),
            elems: elems.iter().map(|e| subst_expr(e, sub)).collect(),
        },
        CheckedExprKind::ArrayRepeat {
            elem_ty,
            value,
            len,
        } => CheckedExprKind::ArrayRepeat {
            elem_ty: elem_ty.substitute(sub),
            value: Box::new(subst_expr(value, sub)),
            len: *len,
        },
        CheckedExprKind::Index {
            target,
            index,
            index_borrow,
            index_drop_temp,
            kind,
            drop_temp_target,
        } => CheckedExprKind::Index {
            target: Box::new(subst_expr(target, sub)),
            index: Box::new(subst_expr(index, sub)),
            index_borrow: *index_borrow,
            index_drop_temp: *index_drop_temp,
            kind: *kind,
            drop_temp_target: *drop_temp_target,
        },
        CheckedExprKind::Var {
            id,
            name,
            mode,
            moves_var,
        } => CheckedExprKind::Var {
            id: *id,
            name: name.clone(),
            mode: *mode,
            moves_var: *moves_var,
        },
        CheckedExprKind::Unary { op, expr: inner } => CheckedExprKind::Unary {
            op: *op,
            expr: Box::new(subst_expr(inner, sub)),
        },
        CheckedExprKind::Try {
            expr: inner,
            kind,
            ret_type,
            early_drops,
        } => CheckedExprKind::Try {
            expr: Box::new(subst_expr(inner, sub)),
            kind: *kind,
            ret_type: ret_type.substitute(sub),
            early_drops: subst_drops(early_drops, sub),
        },
        CheckedExprKind::Binary {
            op,
            lhs,
            rhs,
            lhs_borrow,
            rhs_borrow,
            lhs_drop_temp,
            rhs_drop_temp,
        } => CheckedExprKind::Binary {
            op: *op,
            lhs: Box::new(subst_expr(lhs, sub)),
            rhs: Box::new(subst_expr(rhs, sub)),
            lhs_borrow: *lhs_borrow,
            rhs_borrow: *rhs_borrow,
            lhs_drop_temp: *lhs_drop_temp,
            rhs_drop_temp: *rhs_drop_temp,
        },
        CheckedExprKind::Call { callee, args } => CheckedExprKind::Call {
            callee: match callee {
                Callee::User { name, type_args } => Callee::User {
                    name: name.clone(),
                    type_args: type_args.iter().map(|t| t.substitute(sub)).collect(),
                },
                Callee::Builtin { kind, type_args } => Callee::Builtin {
                    kind: *kind,
                    type_args: type_args.iter().map(|t| t.substitute(sub)).collect(),
                },
                Callee::ClosureVar { id, name, mode } => Callee::ClosureVar {
                    id: *id,
                    name: name.clone(),
                    mode: *mode,
                },
            },
            args: args
                .iter()
                .map(|a| CheckedCallArg {
                    expr: subst_expr(&a.expr, sub),
                    pass_mode: a.pass_mode,
                    deref_box: a.deref_box,
                    view_coercion: a.view_coercion,
                    param_mode: a.param_mode,
                    drop_temp: a.drop_temp,
                    span: a.span,
                })
                .collect(),
        },
        CheckedExprKind::FieldAccess {
            target,
            field_idx,
            field_name,
            drop_temp_target,
        } => CheckedExprKind::FieldAccess {
            target: Box::new(subst_expr(target, sub)),
            field_idx: *field_idx,
            field_name: field_name.clone(),
            drop_temp_target: *drop_temp_target,
        },
        CheckedExprKind::Constructor {
            type_name,
            type_args,
            variant_idx,
            variant_name,
            args,
        } => CheckedExprKind::Constructor {
            type_name: type_name.clone(),
            type_args: type_args.iter().map(|t| t.substitute(sub)).collect(),
            variant_idx: *variant_idx,
            variant_name: variant_name.clone(),
            args: args.iter().map(|a| subst_expr(a, sub)).collect(),
        },
        CheckedExprKind::Case {
            scrutinee,
            scrutinee_borrowed,
            scrutinee_moves_var,
            arms,
        } => CheckedExprKind::Case {
            scrutinee: Box::new(subst_expr(scrutinee, sub)),
            scrutinee_borrowed: *scrutinee_borrowed,
            scrutinee_moves_var: *scrutinee_moves_var,
            arms: arms
                .iter()
                .map(|arm| CheckedCaseArm {
                    pattern: subst_pattern(&arm.pattern, sub),
                    body: subst_expr(&arm.body, sub),
                    end_drops: subst_drops(&arm.end_drops, sub),
                    span: arm.span,
                })
                .collect(),
        },
        CheckedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => CheckedExprKind::If {
            cond: Box::new(subst_expr(cond, sub)),
            then_branch: subst_block(then_branch, sub),
            else_branch: else_branch.as_ref().map(|eb| Box::new(subst_expr(eb, sub))),
        },
        CheckedExprKind::Block(b) => CheckedExprKind::Block(subst_block(b, sub)),
        CheckedExprKind::ThreadScope { body } => CheckedExprKind::ThreadScope {
            body: subst_block(body, sub),
        },
        CheckedExprKind::Spawn {
            mono_id,
            captures,
            body,
            capture_end_drops,
            drop_flag_vars,
        } => CheckedExprKind::Spawn {
            mono_id: *mono_id,
            captures: captures
                .iter()
                .map(|c| CheckedSpawnCapture {
                    outer_id: c.outer_id,
                    inner_id: c.inner_id,
                    name: c.name.clone(),
                    ty: c.ty.substitute(sub),
                    outer_mode: c.outer_mode,
                    capture_mode: c.capture_mode,
                    moves_outer: c.moves_outer,
                    span: c.span,
                })
                .collect(),
            body: subst_block(body, sub),
            capture_end_drops: subst_drops(capture_end_drops, sub),
            drop_flag_vars: drop_flag_vars.clone(),
        },
        CheckedExprKind::Closure {
            mono_id,
            captures,
            params,
            ret_type,
            body,
            param_end_drops,
            drop_flag_vars,
        } => CheckedExprKind::Closure {
            mono_id: *mono_id,
            captures: captures
                .iter()
                .map(|c| CheckedClosureCapture {
                    outer_id: c.outer_id,
                    inner_id: c.inner_id,
                    name: c.name.clone(),
                    ty: c.ty.substitute(sub),
                    outer_mode: c.outer_mode,
                    capture_mode: c.capture_mode,
                    span: c.span,
                })
                .collect(),
            params: params
                .iter()
                .map(|p| TypedParam {
                    id: p.id,
                    name: p.name.clone(),
                    mode: p.mode,
                    ty: p.ty.substitute(sub),
                    span: p.span,
                })
                .collect(),
            ret_type: ret_type.substitute(sub),
            body: subst_block(body, sub),
            param_end_drops: subst_drops(param_end_drops, sub),
            drop_flag_vars: drop_flag_vars.clone(),
        },
        CheckedExprKind::OwnedClosure {
            mono_id,
            captures,
            params,
            ret_type,
            body,
            param_end_drops,
            drop_flag_vars,
        } => CheckedExprKind::OwnedClosure {
            mono_id: *mono_id,
            captures: captures
                .iter()
                .map(|c| CheckedOwnedClosureCapture {
                    outer_id: c.outer_id,
                    inner_id: c.inner_id,
                    name: c.name.clone(),
                    ty: c.ty.substitute(sub),
                    outer_mode: c.outer_mode,
                    capture_mode: c.capture_mode,
                    mutable: c.mutable,
                    moves_outer: c.moves_outer,
                    span: c.span,
                })
                .collect(),
            params: params
                .iter()
                .map(|p| TypedParam {
                    id: p.id,
                    name: p.name.clone(),
                    mode: p.mode,
                    ty: p.ty.substitute(sub),
                    span: p.span,
                })
                .collect(),
            ret_type: ret_type.substitute(sub),
            body: subst_block(body, sub),
            param_end_drops: subst_drops(param_end_drops, sub),
            drop_flag_vars: drop_flag_vars.clone(),
        },
        CheckedExprKind::OwnedClosureCall {
            callee,
            is_place,
            drop_temp_callee,
            args,
        } => CheckedExprKind::OwnedClosureCall {
            callee: Box::new(subst_expr(callee, sub)),
            is_place: *is_place,
            drop_temp_callee: *drop_temp_callee,
            args: args
                .iter()
                .map(|a| CheckedCallArg {
                    expr: subst_expr(&a.expr, sub),
                    pass_mode: a.pass_mode,
                    deref_box: a.deref_box,
                    view_coercion: a.view_coercion,
                    param_mode: a.param_mode,
                    drop_temp: a.drop_temp,
                    span: a.span,
                })
                .collect(),
        },
        CheckedExprKind::Break { drops } => CheckedExprKind::Break {
            drops: subst_drops(drops, sub),
        },
        CheckedExprKind::Continue { drops } => CheckedExprKind::Continue {
            drops: subst_drops(drops, sub),
        },
        CheckedExprKind::Return { value, drops } => CheckedExprKind::Return {
            value: value.as_ref().map(|v| Box::new(subst_expr(v, sub))),
            drops: subst_drops(drops, sub),
        },
    };
    CheckedExpr {
        kind,
        ty: expr.ty.substitute(sub),
        span: expr.span,
    }
}

fn subst_pattern(pat: &CheckedPattern, sub: &HashMap<String, Type>) -> CheckedPattern {
    let kind = match &pat.kind {
        CheckedPatternKind::Wildcard { drop_temp_id } => CheckedPatternKind::Wildcard {
            drop_temp_id: *drop_temp_id,
        },
        CheckedPatternKind::Var { id, name, mode } => CheckedPatternKind::Var {
            id: *id,
            name: name.clone(),
            mode: *mode,
        },
        CheckedPatternKind::Int(v) => CheckedPatternKind::Int(*v),
        CheckedPatternKind::IntRange {
            start,
            end,
            inclusive,
        } => CheckedPatternKind::IntRange {
            start: *start,
            end: *end,
            inclusive: *inclusive,
        },
        CheckedPatternKind::Bool(v) => CheckedPatternKind::Bool(*v),
        CheckedPatternKind::Nil => CheckedPatternKind::Nil,
        CheckedPatternKind::Or(alts) => {
            CheckedPatternKind::Or(alts.iter().map(|a| subst_pattern(a, sub)).collect())
        }
        CheckedPatternKind::Constructor {
            type_name,
            type_args,
            variant_idx,
            variant_name,
            args,
            borrowed,
        } => CheckedPatternKind::Constructor {
            type_name: type_name.clone(),
            type_args: type_args.iter().map(|t| t.substitute(sub)).collect(),
            variant_idx: *variant_idx,
            variant_name: variant_name.clone(),
            args: args.iter().map(|a| subst_pattern(a, sub)).collect(),
            borrowed: *borrowed,
        },
    };
    CheckedPattern {
        kind,
        ty: pat.ty.substitute(sub),
        span: pat.span,
    }
}
