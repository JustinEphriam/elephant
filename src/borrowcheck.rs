use std::collections::{HashMap, HashSet};

use crate::ast::{BinaryOp, ParamMode, UnaryOp};
use crate::span::{Diagnostic, Span};
use crate::types::*;

#[derive(Debug, Clone)]
pub enum DropKind {
    Var,
    OwnedVecSlice { idx_id: VarId, elem_ty: Type },
    Defer { expr: Box<CheckedExpr>, drop_result: bool },
}

#[derive(Debug, Clone)]
pub struct DropTarget {
    pub id: VarId,
    pub ty: Type,
    pub kind: DropKind,
}

#[derive(Debug, Clone)]
pub struct CheckedTest {
    pub name: String,
    pub is_root: bool,
    pub func: CheckedFn,
}

#[derive(Debug, Clone)]
pub struct CheckedModule {
    pub env: TypeEnv,
    pub functions: Vec<CheckedFn>,
    pub tests: Vec<CheckedTest>,
}

#[derive(Debug, Clone)]
pub struct CheckedFn {
    pub is_pub: bool,
    pub name: String,
    pub type_params: Vec<String>,
    pub params: Vec<TypedParam>,
    pub ret_type: Type,
    pub body: CheckedBlock,
    pub param_end_drops: Vec<DropTarget>,
    pub drop_flag_vars: HashSet<VarId>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CheckedClosureCapture {
    pub outer_id: VarId,
    pub inner_id: VarId,
    pub name: String,
    pub ty: Type,
    pub outer_mode: ParamMode,
    pub capture_mode: ClosureCaptureMode,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CheckedOwnedClosureCapture {
    pub outer_id: VarId,
    pub inner_id: VarId,
    pub name: String,
    pub ty: Type,
    pub outer_mode: ParamMode,
    pub capture_mode: CaptureMode,
    pub mutable: bool,
    pub moves_outer: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CheckedBlock {
    pub stmts: Vec<CheckedStmt>,
    pub tail: Option<Box<CheckedExpr>>,
    pub end_drops: Vec<DropTarget>,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum CheckedPlaceStep {
    Field {
        field_idx: usize,
        field_name: String,
        field_ty: Type,
    },
    Index {
        index: Box<CheckedExpr>,
        index_borrow: Option<ArgPassMode>,
        index_drop_temp: bool,
        kind: IndexKind,
        container_ty: Type,
        elem_ty: Type,
    },
}

#[derive(Debug, Clone)]
pub enum CheckedStmt {
    Let {
        id: VarId,
        name: String,
        mutable: bool,
        ty: Type,
        value: CheckedExpr,
        span: Span,
    },
    Assign {
        target_id: VarId,
        target_name: String,
        root_mode: ParamMode,
        steps: Vec<CheckedPlaceStep>,
        value: CheckedExpr,
        pre_drop: Option<DropTarget>,
        pre_drop_field: Option<Type>,
        map_assign: bool,
        span: Span,
    },
    While {
        cond: CheckedExpr,
        body: CheckedBlock,
        span: Span,
    },
    ForRange {
        var_id: VarId,
        var_name: String,
        start: CheckedExpr,
        end: CheckedExpr,
        inclusive: bool,
        body: CheckedBlock,
        span: Span,
    },
    ForVec {
        var_id: VarId,
        var_name: String,
        var_mode: ParamMode,
        elem_ty: Type,
        iter: CheckedExpr,
        borrowed: bool,
        iter_kind: ForIterKind,
        iter_id: Option<VarId>,
        idx_id: Option<VarId>,
        body: CheckedBlock,
        item_end_drops: Vec<DropTarget>,
        outer_drops: Vec<DropTarget>,
        span: Span,
    },
    Expr {
        expr: CheckedExpr,
        drop_result: bool,
    },
}

#[derive(Debug, Clone)]
pub struct CheckedCallArg {
    pub expr: CheckedExpr,
    pub pass_mode: ArgPassMode,
    pub deref_box: bool,
    pub view_coercion: ViewCoercion,
    pub param_mode: ParamMode,
    pub drop_temp: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CheckedSpawnCapture {
    pub outer_id: VarId,
    pub inner_id: VarId,
    pub name: String,
    pub ty: Type,
    pub outer_mode: ParamMode,
    pub capture_mode: CaptureMode,
    pub moves_outer: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CheckedExpr {
    pub kind: CheckedExprKind,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum CheckedExprKind {
    Int(i128),
    Float(f64),
    Bool(bool),
    Nil,
    String(String),
    StrViewLit(String),
    ArrayLit {
        elem_ty: Type,
        elems: Vec<CheckedExpr>,
    },
    ArrayRepeat {
        elem_ty: Type,
        value: Box<CheckedExpr>,
        len: usize,
    },
    Index {
        target: Box<CheckedExpr>,
        index: Box<CheckedExpr>,
        index_borrow: Option<ArgPassMode>,
        index_drop_temp: bool,
        kind: IndexKind,
        drop_temp_target: bool,
    },
    Var {
        id: VarId,
        name: String,
        mode: ParamMode,
        moves_var: bool,
    },
    Unary {
        op: UnaryOp,
        expr: Box<CheckedExpr>,
    },
    Try {
        expr: Box<CheckedExpr>,
        kind: TryKind,
        ret_type: Type,
        early_drops: Vec<DropTarget>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<CheckedExpr>,
        rhs: Box<CheckedExpr>,
        lhs_borrow: Option<ArgPassMode>,
        rhs_borrow: Option<ArgPassMode>,
        lhs_drop_temp: bool,
        rhs_drop_temp: bool,
    },
    Call {
        callee: Callee,
        args: Vec<CheckedCallArg>,
    },
    FieldAccess {
        target: Box<CheckedExpr>,
        field_idx: usize,
        field_name: String,
        drop_temp_target: bool,
    },
    Constructor {
        type_name: String,
        type_args: Vec<Type>,
        variant_idx: usize,
        variant_name: String,
        args: Vec<CheckedExpr>,
    },
    Case {
        scrutinee: Box<CheckedExpr>,
        scrutinee_borrowed: bool,
        scrutinee_moves_var: Option<VarId>,
        arms: Vec<CheckedCaseArm>,
    },
    If {
        cond: Box<CheckedExpr>,
        then_branch: CheckedBlock,
        else_branch: Option<Box<CheckedExpr>>,
    },
    Block(CheckedBlock),
    Spawn {
        mono_id: u32,
        captures: Vec<CheckedSpawnCapture>,
        body: CheckedBlock,
        capture_end_drops: Vec<DropTarget>,
        drop_flag_vars: HashSet<VarId>,
    },
    Closure {
        mono_id: u32,
        captures: Vec<CheckedClosureCapture>,
        params: Vec<TypedParam>,
        ret_type: Type,
        body: CheckedBlock,
        param_end_drops: Vec<DropTarget>,
        drop_flag_vars: HashSet<VarId>,
    },
    OwnedClosure {
        mono_id: u32,
        captures: Vec<CheckedOwnedClosureCapture>,
        params: Vec<TypedParam>,
        ret_type: Type,
        body: CheckedBlock,
        param_end_drops: Vec<DropTarget>,
        drop_flag_vars: HashSet<VarId>,
    },
    OwnedClosureCall {
        callee: Box<CheckedExpr>,
        is_place: bool,
        drop_temp_callee: bool,
        args: Vec<CheckedCallArg>,
    },
    ThreadScope {
        body: CheckedBlock,
    },
    Break {
        drops: Vec<DropTarget>,
    },
    Continue {
        drops: Vec<DropTarget>,
    },
    Return {
        value: Option<Box<CheckedExpr>>,
        drops: Vec<DropTarget>,
    },
}

#[derive(Debug, Clone)]
pub struct CheckedCaseArm {
    pub pattern: CheckedPattern,
    pub body: CheckedExpr,
    pub end_drops: Vec<DropTarget>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CheckedPattern {
    pub kind: CheckedPatternKind,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum CheckedPatternKind {
    Wildcard {
        drop_temp_id: Option<VarId>,
    },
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
    Or(Vec<CheckedPattern>),
    Constructor {
        type_name: String,
        type_args: Vec<Type>,
        variant_idx: usize,
        variant_name: String,
        args: Vec<CheckedPattern>,
        borrowed: bool,
    },
}

#[derive(Debug, Clone)]
enum OwnershipState {
    Owned,
    Moved(Span),
    MaybeMoved(Span),
    SharedBorrow,
    MutBorrow,
}

#[derive(Debug, Clone)]
struct VarState {
    name: String,
    ty: Type,
    mutable: bool,
    is_copy: bool,
    state: OwnershipState,
    unreassigned_path: Option<(String, Span)>,
    decl_span: Span,
    case_freeze_spans: Vec<Span>,
    for_freeze_spans: Vec<Span>,
    scope_freeze_spans: Vec<Span>,
    defer_pin_spans: Vec<Span>,
    view_freeze_spans: Vec<Span>,
    decl_depth: usize,
}

enum ScopeEntry {
    Var(VarId),
    OwnedVecSlice {
        iter_id: VarId,
        idx_id: VarId,
        vec_ty: Type,
        elem_ty: Type,
    },
    Defer {
        expr: CheckedExpr,
        drop_result: bool,
        pinned_vars: Vec<VarId>,
    },
}

pub fn borrowcheck_module(module: &TypedModule) -> Result<CheckedModule, Diagnostic> {
    let mut functions = Vec::with_capacity(module.functions.len());
    for f in &module.functions {
        functions.push(borrowcheck_fn(&module.env, f)?);
    }
    let mut tests = Vec::with_capacity(module.tests.len());
    for t in &module.tests {
        tests.push(CheckedTest {
            name: t.name.clone(),
            is_root: t.is_root,
            func: borrowcheck_fn(&module.env, &t.func)?,
        });
    }
    Ok(CheckedModule {
        env: module.env.clone(),
        functions,
        tests,
    })
}

fn borrowcheck_fn(env: &TypeEnv, f: &TypedFn) -> Result<CheckedFn, Diagnostic> {
    let mut bc = BorrowChecker {
        env,
        vars: HashMap::new(),
        scopes: Vec::new(),
        drop_flag_vars: HashSet::new(),
        loop_outer_cutoff: None,
        defer_outer_cutoff: None,
        defer_span: None,
        loop_scope_depths: Vec::new(),
        loop_frames: Vec::new(),
        view_sources: HashMap::new(),
        current_depth: 0,
        next_synth_id: 100_000,
    };
    bc.check_fn(f)
}

struct LoopFrame {
    outer: HashSet<VarId>,
    header_span: Span,
    allow_moves: bool,
    moved: Vec<(VarId, Span)>,
    break_moved: Vec<(VarId, Span)>,
}

struct BorrowChecker<'a> {
    env: &'a TypeEnv,
    vars: HashMap<VarId, VarState>,
    scopes: Vec<Vec<ScopeEntry>>,
    drop_flag_vars: HashSet<VarId>,
    loop_outer_cutoff: Option<HashSet<VarId>>,
    defer_outer_cutoff: Option<HashSet<VarId>>,
    defer_span: Option<Span>,
    loop_scope_depths: Vec<usize>,
    loop_frames: Vec<LoopFrame>,
    view_sources: HashMap<VarId, Vec<(VarId, Vec<usize>, String)>>,
    current_depth: usize,
    next_synth_id: u32,
}

impl<'a> BorrowChecker<'a> {
    fn fresh_synth_id(&mut self) -> VarId {
        let id = VarId(self.next_synth_id);
        self.next_synth_id += 1;
        id
    }

    fn push_loop_frame(&mut self, outer: HashSet<VarId>, header_span: Span, allow_moves: bool) {
        self.loop_frames.push(LoopFrame {
            outer,
            header_span,
            allow_moves,
            moved: Vec::new(),
            break_moved: Vec::new(),
        });
    }

    fn reassignment_error(&self, id: VarId, moved_at: Span, span: Span, what: &str) -> Diagnostic {
        let vs = &self.vars[&id];
        let mut diag = Diagnostic::new(
            format!(
                "`{}` is moved inside a loop but not reassigned before {}; assign a new value to `{}` on every path or borrow it instead",
                vs.name, what, vs.name
            ),
            span,
        )
        .with_note("value moved here", moved_at);
        if let Some((path_msg, path_span)) = &vs.unreassigned_path {
            diag = diag.with_note(path_msg.clone(), *path_span);
        }
        diag
    }

    fn finish_loop_frame(&mut self, body_diverges: bool, span: Span) -> Result<(), Diagnostic> {
        let frame = self.loop_frames.pop().unwrap();
        if !body_diverges {
            for (id, moved_at) in &frame.moved {
                if !matches!(self.vars[id].state, OwnershipState::Owned) {
                    return Err(self.reassignment_error(*id, *moved_at, span, "the end of the loop body"));
                }
            }
        }
        for (id, _) in &frame.moved {
            if let Some(vs) = self.vars.get_mut(id) {
                vs.state = OwnershipState::Owned;
                vs.unreassigned_path = None;
            }
        }
        for (id, moved_at) in &frame.break_moved {
            if let Some(vs) = self.vars.get_mut(id) {
                vs.state = OwnershipState::MaybeMoved(*moved_at);
                vs.unreassigned_path = None;
            }
            self.drop_flag_vars.insert(*id);
        }
        Ok(())
    }

    fn note_loop_break(&mut self) {
        let Some(frame) = self.loop_frames.last() else {
            return;
        };
        let mut found = Vec::new();
        for (id, moved_at) in &frame.moved {
            if matches!(
                self.vars[id].state,
                OwnershipState::Moved(_) | OwnershipState::MaybeMoved(_)
            ) {
                found.push((*id, *moved_at));
            }
        }
        let frame = self.loop_frames.last_mut().unwrap();
        for f in found {
            if !frame.break_moved.iter().any(|(i, _)| *i == f.0) {
                frame.break_moved.push(f);
            }
        }
    }

    fn verify_loop_continue(&self, span: Span) -> Result<(), Diagnostic> {
        let Some(frame) = self.loop_frames.last() else {
            return Ok(());
        };
        for (id, moved_at) in &frame.moved {
            if !matches!(self.vars[id].state, OwnershipState::Owned) {
                return Err(self.reassignment_error(*id, *moved_at, span, "`continue`"));
            }
        }
        Ok(())
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn entry_to_drop(&self, entry: &ScopeEntry) -> Option<DropTarget> {
        match entry {
            ScopeEntry::Var(id) => {
                let vs = self.vars.get(id)?;
                if !vs.is_copy
                    && matches!(
                        vs.state,
                        OwnershipState::Owned | OwnershipState::MaybeMoved(_)
                    )
                {
                    Some(DropTarget {
                        id: *id,
                        ty: vs.ty.clone(),
                        kind: DropKind::Var,
                    })
                } else {
                    None
                }
            }
            ScopeEntry::OwnedVecSlice {
                iter_id,
                idx_id,
                vec_ty,
                elem_ty,
            } => Some(DropTarget {
                id: *iter_id,
                ty: vec_ty.clone(),
                kind: DropKind::OwnedVecSlice {
                    idx_id: *idx_id,
                    elem_ty: elem_ty.clone(),
                },
            }),
            ScopeEntry::Defer {
                expr, drop_result, ..
            } => Some(DropTarget {
                id: VarId(u32::MAX),
                ty: Type::Nil,
                kind: DropKind::Defer {
                    expr: Box::new(expr.clone()),
                    drop_result: *drop_result,
                },
            }),
        }
    }

    fn unpin_scope(&mut self, entries: &[ScopeEntry]) {
        for entry in entries {
            if let ScopeEntry::Defer { pinned_vars, .. } = entry {
                for id in pinned_vars {
                    if let Some(vs) = self.vars.get_mut(id) {
                        vs.defer_pin_spans.pop();
                    }
                }
            }
        }
    }

    fn discard_diverged_scope(&mut self) {
        let entries = self.scopes.pop().unwrap_or_default();
        self.unpin_scope(&entries);
    }

    fn pop_scope_drops(&mut self) -> Vec<DropTarget> {
        let entries = self.scopes.pop().unwrap_or_default();
        self.unpin_scope(&entries);
        let mut drops = Vec::new();
        for entry in entries.iter().rev() {
            if let Some(d) = self.entry_to_drop(entry) {
                drops.push(d);
            }
        }
        drops
    }

    fn all_live_drops(&self) -> Vec<DropTarget> {
        self.live_drops_from_depth(0)
    }

    fn loop_live_drops(&mut self) -> Vec<DropTarget> {
        let depth = *self.loop_scope_depths.last().unwrap_or(&0);
        let drops = self.live_drops_from_depth(depth);
        for d in &drops {
            if matches!(d.kind, DropKind::Var) {
                if let Some(vs) = self.vars.get(&d.id) {
                    if matches!(vs.state, OwnershipState::MaybeMoved(_)) {
                        self.drop_flag_vars.insert(d.id);
                    }
                }
            }
        }
        drops
    }

    fn live_drops_from_depth(&self, depth: usize) -> Vec<DropTarget> {
        let mut drops = Vec::new();
        for scope in self.scopes[depth..].iter().rev() {
            for entry in scope.iter().rev() {
                if let Some(d) = self.entry_to_drop(entry) {
                    drops.push(d);
                }
            }
        }
        drops
    }

    fn add_var(
        &mut self,
        id: VarId,
        name: String,
        ty: Type,
        mutable: bool,
        mode: ParamMode,
        decl_span: Span,
    ) {
        let is_copy = self.env.is_copy(&ty);
        let state = match mode {
            ParamMode::Owned => OwnershipState::Owned,
            ParamMode::Ref => OwnershipState::SharedBorrow,
            ParamMode::Mut => OwnershipState::MutBorrow,
        };
        self.vars.insert(
            id,
            VarState {
                name,
                ty,
                mutable,
                is_copy,
                state,
                unreassigned_path: None,
                decl_span,
                case_freeze_spans: Vec::new(),
                for_freeze_spans: Vec::new(),
                scope_freeze_spans: Vec::new(),
                defer_pin_spans: Vec::new(),
                view_freeze_spans: Vec::new(),
                decl_depth: self.current_depth,
            },
        );
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(ScopeEntry::Var(id));
        }
    }

    fn check_not_frozen(&self, vs: &VarState, verb: &str, suffix: &str, span: Span, help: &str) -> Result<(), Diagnostic> {
        if let Some(&freeze_span) = vs.case_freeze_spans.last() {
            return Err(Diagnostic::new(
                format!(
                    "cannot {} `{}`{} while it is borrowed by `case &{}`",
                    verb, vs.name, suffix, vs.name
                ),
                span,
            )
            .with_note("borrowed by `case` scrutinee here", freeze_span)
            .with_help(help));
        }
        if let Some(&freeze_span) = vs.for_freeze_spans.last() {
            return Err(Diagnostic::new(
                format!(
                    "cannot {} `{}`{} while it is borrowed by a `for` loop",
                    verb, vs.name, suffix
                ),
                span,
            )
            .with_note("borrowed by `for` loop here", freeze_span)
            .with_help(help));
        }
        if let Some(&freeze_span) = vs.scope_freeze_spans.last() {
            return Err(Diagnostic::new(
                format!(
                    "cannot {} `{}`{} while it is frozen by an enclosing `thread.scope`",
                    verb, vs.name, suffix
                ),
                span,
            )
            .with_note("frozen by `thread.scope` here", freeze_span)
            .with_help(help));
        }
        if let Some(&freeze_span) = vs.view_freeze_spans.last() {
            return Err(Diagnostic::new(
                format!(
                    "cannot {} `{}`{} while it is borrowed by a view",
                    verb, vs.name, suffix
                ),
                span,
            )
            .with_note("view borrows variable here", freeze_span)
            .with_help(help));
        }
        Ok(())
    }

    fn check_fn(&mut self, f: &TypedFn) -> Result<CheckedFn, Diagnostic> {
        self.push_scope();
        for p in &f.params {
            self.add_var(
                p.id,
                p.name.clone(),
                p.ty.clone(),
                p.mode == ParamMode::Mut,
                p.mode,
                p.span,
            );
        }
        let body = self.check_block(&f.body)?;
        let param_end_drops = self.pop_scope_drops();
        Ok(CheckedFn {
            is_pub: f.is_pub,
            name: f.name.clone(),
            type_params: f.type_params.clone(),
            params: f.params.clone(),
            ret_type: f.ret_type.clone(),
            body,
            param_end_drops,
            drop_flag_vars: self.drop_flag_vars.clone(),
            span: f.span,
        })
    }

    fn collect_view_sources(&self, expr: &TypedExpr) -> Vec<(VarId, Vec<usize>, String)> {
        if !expr.ty.is_view() {
            return Vec::new();
        }
        match &expr.kind {
            TypedExprKind::Var { id, .. } => {
                self.view_sources.get(id).cloned().unwrap_or_default()
            }
            TypedExprKind::Call {
                callee: Callee::Builtin { kind, .. },
                args,
            } => match kind {
                BuiltinFn::StrAsView
                | BuiltinFn::VecAsSlice
                | BuiltinFn::VecSlice
                | BuiltinFn::ArrAsSlice
                | BuiltinFn::ArrSlice
                | BuiltinFn::ArenaStr
                | BuiltinFn::ArenaSlice => {
                    if let Some((id, name, _, path)) =
                        args.first().and_then(|a| extract_typed_place(&a.expr))
                    {
                        vec![(id, path, name)]
                    } else {
                        Vec::new()
                    }
                }
                BuiltinFn::StrView
                | BuiltinFn::StrTrim
                | BuiltinFn::StrTrimStart
                | BuiltinFn::StrTrimEnd
                | BuiltinFn::StrStripPrefix
                | BuiltinFn::StrStripSuffix
                | BuiltinFn::PathDirname
                | BuiltinFn::PathBasename
                | BuiltinFn::PathStem
                | BuiltinFn::PathExt
                | BuiltinFn::SliceSub => {
                    if let Some(a0) = args.first() {
                        if a0.view_coercion != ViewCoercion::None {
                            if let Some((id, name, _, path)) = extract_typed_place(&a0.expr) {
                                vec![(id, path, name)]
                            } else {
                                Vec::new()
                            }
                        } else {
                            self.collect_view_sources(&a0.expr)
                        }
                    } else {
                        Vec::new()
                    }
                }
                _ => Vec::new(),
            },
            TypedExprKind::Block(b) => b
                .tail
                .as_ref()
                .map(|t| self.collect_view_sources(t))
                .unwrap_or_default(),
            TypedExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let mut out = then_branch
                    .tail
                    .as_ref()
                    .map(|t| self.collect_view_sources(t))
                    .unwrap_or_default();
                if let Some(eb) = else_branch {
                    out.extend(self.collect_view_sources(eb));
                }
                out
            }
            TypedExprKind::Case { arms, .. } => {
                let mut out = Vec::new();
                for arm in arms {
                    out.extend(self.collect_view_sources(&arm.body));
                }
                out
            }
            _ => Vec::new(),
        }
    }

    fn reject_escaping_view(
        &self,
        expr: &TypedExpr,
        min_decl_depth: usize,
        span: Span,
    ) -> Result<(), Diagnostic> {
        if !expr.ty.is_view() {
            return Ok(());
        }
        for (src_id, _, src_name) in self.collect_view_sources(expr) {
            if let Some(vs) = self.vars.get(&src_id) {
                if vs.decl_depth >= min_decl_depth {
                    return Err(Diagnostic::new(
                        format!(
                            "cannot return a view borrowing local variable `{}` from this block",
                            src_name
                        ),
                        span,
                    )
                    .with_note(format!("local variable `{}` declared here", src_name), vs.decl_span)
                    .with_help(
                        "convert the view to an owned `String` or `Vec` before returning (e.g. `str.to_string(...)` or `slice.to_vec(...)`)",
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_block(&mut self, block: &TypedBlock) -> Result<CheckedBlock, Diagnostic> {
        self.push_scope();
        self.current_depth += 1;
        let block_depth = self.current_depth;
        let mut block_view_freezes: Vec<VarId> = Vec::new();
        let mut stmts = Vec::with_capacity(block.stmts.len());
        let mut diverged = false;
        let result: Result<(Option<Box<CheckedExpr>>, Vec<DropTarget>), Diagnostic> = (|| {
            for s in &block.stmts {
                if let TypedStmt::Defer { expr, .. } = s {
                    self.check_defer(expr)?;
                    continue;
                }
                let cs = self.check_stmt_in_block(s, &mut block_view_freezes)?;
                if stmt_diverges(&cs) {
                    diverged = true;
                }
                stmts.push(cs);
            }

            let tail = if let Some(t) = &block.tail {
                let ct = self.check_expr_move(t)?;
                if expr_diverges(&ct) {
                    diverged = true;
                } else {
                    self.reject_escaping_view(t, block_depth, t.span)?;
                }
                Some(Box::new(ct))
            } else {
                None
            };

            let end_drops = if diverged {
                self.discard_diverged_scope();
                Vec::new()
            } else {
                self.pop_scope_drops()
            };
            Ok((tail, end_drops))
        })();

        for id in block_view_freezes {
            if let Some(vs) = self.vars.get_mut(&id) {
                vs.view_freeze_spans.pop();
            }
        }
        self.current_depth -= 1;

        match result {
            Ok((tail, end_drops)) => Ok(CheckedBlock {
                stmts,
                tail,
                end_drops,
                ty: block.ty.clone(),
                span: block.span,
            }),
            Err(e) => {
                self.discard_diverged_scope();
                Err(e)
            }
        }
    }

    fn check_stmt_in_block(
        &mut self,
        stmt: &TypedStmt,
        block_view_freezes: &mut Vec<VarId>,
    ) -> Result<CheckedStmt, Diagnostic> {
        match stmt {
            TypedStmt::Let {
                id,
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                let val = self.check_expr_move(value)?;
                if value.ty.is_view() {
                    let sources = self.collect_view_sources(value);
                    for (src_id, _, _) in &sources {
                        if let Some(vs) = self.vars.get_mut(src_id) {
                            vs.view_freeze_spans.push(value.span);
                            block_view_freezes.push(*src_id);
                        }
                    }
                    self.view_sources.insert(*id, sources);
                }
                self.add_var(*id, name.clone(), ty.clone(), *mutable, ParamMode::Owned, *span);
                Ok(CheckedStmt::Let {
                    id: *id,
                    name: name.clone(),
                    mutable: *mutable,
                    ty: ty.clone(),
                    value: val,
                    span: *span,
                })
            }
            TypedStmt::Assign {
                target_id,
                target_name,
                root_mode,
                steps,
                value,
                span,
            } => {
                let val = self.check_expr_move(value)?;
                let mut checked_steps = Vec::with_capacity(steps.len());
                for step in steps {
                    match step {
                        TypedPlaceStep::Field {
                            field_idx,
                            field_name,
                            field_ty,
                        } => {
                            checked_steps.push(CheckedPlaceStep::Field {
                                field_idx: *field_idx,
                                field_name: field_name.clone(),
                                field_ty: field_ty.clone(),
                            });
                        }
                        TypedPlaceStep::Index {
                            index,
                            index_borrow,
                            kind,
                            container_ty,
                            elem_ty,
                        } => {
                            let idx_c = self.check_maybe_borrowed_operand(index, *index_borrow)?;
                            let index_drop_temp = *index_borrow == Some(ArgPassMode::TempBorrow)
                                && !self.env.is_copy(&index.ty);
                            checked_steps.push(CheckedPlaceStep::Index {
                                index: Box::new(idx_c),
                                index_borrow: *index_borrow,
                                index_drop_temp,
                                kind: *kind,
                                container_ty: container_ty.clone(),
                                elem_ty: elem_ty.clone(),
                            });
                        }
                    }
                }
                if !checked_steps.is_empty() {
                    self.ensure_var_usable(*target_id, *span)?;
                }
                let vs = &self.vars[target_id];
                if matches!(vs.state, OwnershipState::SharedBorrow) {
                    return Err(Diagnostic::new(
                        format!("cannot mutate through shared `&` borrow `{}`", target_name),
                        *span,
                    )
                    .with_note(format!("shared `&` borrow `{}` declared here", target_name), vs.decl_span)
                    .with_help(format!("change parameter or binding `{}` to `mut` if mutation is needed", target_name)));
                }
                if !vs.mutable {
                    return Err(Diagnostic::new(
                        format!(
                            "cannot mutate immutable variable `{}`; declare it with `let mut`",
                            target_name
                        ),
                        *span,
                    )
                    .with_note(format!("immutable `{}` declared here", target_name), vs.decl_span)
                    .with_help(format!("change `let {}` to `let mut {}`", target_name, target_name)));
                }
                self.check_not_frozen(
                    vs,
                    "mutate",
                    "",
                    *span,
                    "perform the mutation after the borrow or scope ends",
                )?;
                let vs = self.vars.get_mut(target_id).unwrap();

                let map_assign = matches!(
                    checked_steps.last(),
                    Some(CheckedPlaceStep::Index {
                        kind: IndexKind::Map,
                        ..
                    })
                );
                let mut pre_drop = None;
                let mut pre_drop_field = None;
                if checked_steps.is_empty() {
                    if *root_mode == ParamMode::Mut {
                        if !vs.is_copy {
                            pre_drop_field = Some(vs.ty.clone());
                        }
                    } else {
                        if !vs.is_copy
                            && matches!(
                                vs.state,
                                OwnershipState::Owned | OwnershipState::MaybeMoved(_)
                            )
                        {
                            if matches!(vs.state, OwnershipState::MaybeMoved(_)) {
                                self.drop_flag_vars.insert(*target_id);
                            }
                            pre_drop = Some(DropTarget {
                                id: *target_id,
                                ty: vs.ty.clone(),
                                kind: DropKind::Var,
                            });
                        }
                        vs.state = OwnershipState::Owned;
                        vs.unreassigned_path = None;
                    }
                } else if !map_assign {
                    let final_ty = match checked_steps.last().unwrap() {
                        CheckedPlaceStep::Field { field_ty, .. } => field_ty.clone(),
                        CheckedPlaceStep::Index { elem_ty, .. } => elem_ty.clone(),
                    };
                    if !self.env.is_copy(&final_ty) {
                        pre_drop_field = Some(final_ty);
                    }
                }

                Ok(CheckedStmt::Assign {
                    target_id: *target_id,
                    target_name: target_name.clone(),
                    root_mode: *root_mode,
                    steps: checked_steps,
                    value: val,
                    pre_drop,
                    pre_drop_field,
                    map_assign,
                    span: *span,
                })
            }
            TypedStmt::While { cond, body, span } => {
                let prev_cutoff = self.loop_outer_cutoff.clone();
                let outer_ids: HashSet<VarId> = self.vars.keys().copied().collect();
                self.push_loop_frame(outer_ids.clone(), *span, false);
                self.loop_outer_cutoff = Some(outer_ids);

                let cond_res = self.check_expr_move(cond);
                if cond_res.is_err() {
                    self.loop_frames.pop();
                    self.loop_outer_cutoff = prev_cutoff.clone();
                }
                let cond_c = cond_res?;
                self.loop_frames.last_mut().unwrap().allow_moves = true;
                self.loop_scope_depths.push(self.scopes.len());
                let body_res = self.check_block(body);
                self.loop_scope_depths.pop();
                let body_res = match body_res {
                    Ok(b) => self.finish_loop_frame(block_diverges(&b), *span).map(|_| b),
                    Err(e) => {
                        self.loop_frames.pop();
                        Err(e)
                    }
                };

                self.loop_outer_cutoff = prev_cutoff;
                let body_c = body_res?;
                Ok(CheckedStmt::While {
                    cond: cond_c,
                    body: body_c,
                    span: *span,
                })
            }
            TypedStmt::ForRange {
                var_id,
                var_name,
                start,
                end,
                inclusive,
                body,
                span,
            } => {
                let start_c = self.check_expr_move(start)?;
                let end_c = self.check_expr_move(end)?;
                let prev_cutoff = self.loop_outer_cutoff.clone();
                let outer_ids: HashSet<VarId> = self.vars.keys().copied().collect();
                self.push_loop_frame(outer_ids.clone(), *span, true);
                self.loop_outer_cutoff = Some(outer_ids);

                self.loop_scope_depths.push(self.scopes.len());
                self.push_scope();
                self.current_depth += 1;
                self.add_var(
                    *var_id,
                    var_name.clone(),
                    Type::Int,
                    false,
                    ParamMode::Owned,
                    *span,
                );
                let body_res = self.check_block(body);
                let body_res = match body_res {
                    Ok(b) => self.finish_loop_frame(block_diverges(&b), *span).map(|_| b),
                    Err(e) => {
                        self.loop_frames.pop();
                        Err(e)
                    }
                };
                self.current_depth -= 1;
                let _ = self.pop_scope_drops();
                self.loop_scope_depths.pop();

                self.loop_outer_cutoff = prev_cutoff;
                let body_c = body_res?;
                Ok(CheckedStmt::ForRange {
                    var_id: *var_id,
                    var_name: var_name.clone(),
                    start: start_c,
                    end: end_c,
                    inclusive: *inclusive,
                    body: body_c,
                    span: *span,
                })
            }
            TypedStmt::ForVec {
                var_id,
                var_name,
                var_mode,
                elem_ty,
                iter,
                borrowed,
                iter_kind,
                iter_var,
                body,
                span,
            } => {
                let mut iter_id = None;
                let mut idx_id = None;
                let slice_sources = if *iter_kind == ForIterKind::Slice {
                    self.collect_view_sources(iter)
                } else {
                    Vec::new()
                };
                let iter_c = if *borrowed {
                    if *iter_kind != ForIterKind::Slice && extract_typed_place(iter).is_some() {
                        self.check_place_borrowed(iter, false)?
                    } else {
                        let ic = self.check_expr_move(iter)?;
                        let tid = self.fresh_synth_id();
                        iter_id = Some(tid);
                        ic
                    }
                } else {
                    let ic = self.check_expr_move(iter)?;
                    iter_id = Some(self.fresh_synth_id());
                    idx_id = Some(self.fresh_synth_id());
                    ic
                };

                self.push_scope();
                if *borrowed {
                    if let Some(tid) = iter_id {
                        self.add_var(
                            tid,
                            "__for_tmp".into(),
                            iter.ty.clone(),
                            false,
                            ParamMode::Owned,
                            iter.span,
                        );
                    }
                    if let Some(vid) = iter_var {
                        if let Some(vs) = self.vars.get_mut(vid) {
                            vs.for_freeze_spans.push(iter.span);
                        }
                    }
                    for (src_id, _, _) in &slice_sources {
                        if let Some(vs) = self.vars.get_mut(src_id) {
                            vs.for_freeze_spans.push(iter.span);
                        }
                    }
                } else if let (Some(it_id), Some(ix_id)) = (iter_id, idx_id) {
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.push(ScopeEntry::OwnedVecSlice {
                            iter_id: it_id,
                            idx_id: ix_id,
                            vec_ty: iter.ty.clone(),
                            elem_ty: elem_ty.clone(),
                        });
                    }
                }

                let prev_cutoff = self.loop_outer_cutoff.clone();
                let outer_ids: HashSet<VarId> = self.vars.keys().copied().collect();
                self.push_loop_frame(outer_ids.clone(), *span, true);
                self.loop_outer_cutoff = Some(outer_ids);

                self.loop_scope_depths.push(self.scopes.len());
                self.push_scope();
                self.current_depth += 1;
                self.add_var(
                    *var_id,
                    var_name.clone(),
                    elem_ty.clone(),
                    false,
                    *var_mode,
                    *span,
                );
                let body_res = self.check_block(body);
                let body_res = match body_res {
                    Ok(b) => self.finish_loop_frame(block_diverges(&b), *span).map(|_| b),
                    Err(e) => {
                        self.loop_frames.pop();
                        Err(e)
                    }
                };
                self.current_depth -= 1;
                let item_end_drops = self.pop_scope_drops();
                self.loop_scope_depths.pop();

                self.loop_outer_cutoff = prev_cutoff;
                if *borrowed {
                    if let Some(vid) = iter_var {
                        if let Some(vs) = self.vars.get_mut(vid) {
                            vs.for_freeze_spans.pop();
                        }
                    }
                    for (src_id, _, _) in &slice_sources {
                        if let Some(vs) = self.vars.get_mut(src_id) {
                            vs.for_freeze_spans.pop();
                        }
                    }
                }
                let outer_drops = self.pop_scope_drops();

                let body_c = body_res?;
                Ok(CheckedStmt::ForVec {
                    var_id: *var_id,
                    var_name: var_name.clone(),
                    var_mode: *var_mode,
                    elem_ty: elem_ty.clone(),
                    iter: iter_c,
                    borrowed: *borrowed,
                    iter_kind: *iter_kind,
                    iter_id,
                    idx_id,
                    body: body_c,
                    item_end_drops,
                    outer_drops,
                    span: *span,
                })
            }
            TypedStmt::Defer { .. } => unreachable!(),
            TypedStmt::Expr(expr) => {
                let expr_c = self.check_expr_move(expr)?;
                let drop_result = !self.env.is_copy(&expr.ty) && !expr_diverges(&expr_c);
                Ok(CheckedStmt::Expr {
                    expr: expr_c,
                    drop_result,
                })
            }
        }
    }

    fn ensure_var_usable(&self, id: VarId, span: Span) -> Result<(), Diagnostic> {
        let vs = &self.vars[&id];
        match &vs.state {
            OwnershipState::Moved(move_span) => Err(Diagnostic::new(
                format!("use of moved value `{}`", vs.name),
                span,
            )
            .with_note("value moved here", *move_span)
            .with_note(format!("`{}` declared here", vs.name), vs.decl_span)
            .with_help(format!(
                "borrow `{}` with `&{}` instead of moving it, or call `clone(&{})` first",
                vs.name, vs.name, vs.name
            ))),
            OwnershipState::MaybeMoved(move_span) => Err(Diagnostic::new(
                format!("use of partially moved value `{}`", vs.name),
                span,
            )
            .with_note("value may have been moved here", *move_span)
            .with_note(format!("`{}` declared here", vs.name), vs.decl_span)
            .with_help(format!(
                "reassign `{}` on every branch or borrow with `&{}`",
                vs.name, vs.name
            ))),
            _ => Ok(()),
        }
    }

    fn move_var(&mut self, id: VarId, span: Span) -> Result<bool, Diagnostic> {
        self.ensure_var_usable(id, span)?;
        let vs = &self.vars[&id];
        if vs.is_copy {
            return Ok(false);
        }
        match vs.state {
            OwnershipState::SharedBorrow => {
                return Err(Diagnostic::new(
                    format!(
                        "cannot move owned value `{}` out of a `&` borrow; use `clone(&{})`",
                        vs.name, vs.name
                    ),
                    span,
                )
                .with_note(format!("shared `&` borrow `{}` declared here", vs.name), vs.decl_span)
                .with_help(format!("call `clone(&{})` to get an owned copy", vs.name)));
            }
            OwnershipState::MutBorrow => {
                return Err(Diagnostic::new(
                    format!(
                        "cannot move owned value `{}` out of a `mut` borrow",
                        vs.name
                    ),
                    span,
                )
                .with_note(format!("mutable borrow `{}` declared here", vs.name), vs.decl_span)
                .with_help(format!(
                    "clone `&{}` if the type is `Clone`, or pass `{}` as `mut` instead of moving",
                    vs.name, vs.name
                )));
            }
            OwnershipState::Owned => {}
            OwnershipState::Moved(_) | OwnershipState::MaybeMoved(_) => unreachable!(),
        }
        self.check_not_frozen(
            vs,
            "move",
            "",
            span,
            "borrow with `&` instead, or wait until the borrow or scope ends",
        )?;
        for frame in &self.loop_frames {
            if frame.outer.contains(&id) && !frame.allow_moves {
                return Err(Diagnostic::new(
                    format!(
                        "cannot move outer variable `{}` in a loop condition; borrow it with `&{}` or `mut {}` instead",
                        vs.name, vs.name, vs.name
                    ),
                    span,
                )
                .with_note("loop begins here", frame.header_span));
            }
        }
        if let Some(outer) = &self.defer_outer_cutoff {
            if outer.contains(&id) {
                return Err(Diagnostic::new(
                    format!(
                        "cannot move outer variable `{}` inside `defer`; borrow it with `&{}` or `mut {}` instead",
                        vs.name, vs.name, vs.name
                    ),
                    span,
                )
                .with_note("deferred expression here", self.defer_span.unwrap_or(span)));
            }
        }
        if let Some(&pin_span) = vs.defer_pin_spans.last() {
            return Err(Diagnostic::new(
                format!(
                    "cannot move `{}` while it is referenced by a pending `defer`",
                    vs.name
                ),
                span,
            )
            .with_note("referenced by pending `defer` here", pin_span)
            .with_help("borrow with `&` instead of moving while the `defer` is in scope"));
        }
        for frame in &mut self.loop_frames {
            if frame.outer.contains(&id) && !frame.moved.iter().any(|(i, _)| *i == id) {
                frame.moved.push((id, span));
            }
        }
        self.vars.get_mut(&id).unwrap().state = OwnershipState::Moved(span);
        Ok(true)
    }

    fn check_borrow_var(&self, id: VarId, mutable: bool, span: Span) -> Result<(), Diagnostic> {
        self.ensure_var_usable(id, span)?;
        let vs = &self.vars[&id];
        if mutable {
            if !vs.mutable {
                return Err(Diagnostic::new(
                    format!(
                        "cannot borrow immutable variable `{}` as `mut`; declare it with `let mut`",
                        vs.name
                    ),
                    span,
                )
                .with_note(format!("immutable `{}` declared here", vs.name), vs.decl_span)
                .with_help(format!("change `let {}` to `let mut {}`", vs.name, vs.name)));
            }
            if matches!(vs.state, OwnershipState::SharedBorrow) {
                return Err(Diagnostic::new(
                    format!("cannot borrow `{}` as `mut` because it is a `&` borrow", vs.name),
                    span,
                )
                .with_note(format!("shared `&` borrow `{}` declared here", vs.name), vs.decl_span)
                .with_help(format!("change parameter or binding `{}` from `&` to `mut`", vs.name)));
            }
            self.check_not_frozen(
                vs,
                "borrow",
                " as `mut`",
                span,
                "borrow mutably only after the active borrow or scope ends",
            )?;
        }
        Ok(())
    }

    fn check_expr_move(&mut self, expr: &TypedExpr) -> Result<CheckedExpr, Diagnostic> {
        let kind = match &expr.kind {
            TypedExprKind::Int(v) => CheckedExprKind::Int(*v),
            TypedExprKind::Float(v) => CheckedExprKind::Float(*v),
            TypedExprKind::Bool(v) => CheckedExprKind::Bool(*v),
            TypedExprKind::Nil => CheckedExprKind::Nil,
            TypedExprKind::String(s) => CheckedExprKind::String(s.clone()),
            TypedExprKind::StrViewLit(s) => CheckedExprKind::StrViewLit(s.clone()),
            TypedExprKind::ArrayLit { elem_ty, elems } => {
                let mut celems = Vec::with_capacity(elems.len());
                for e in elems {
                    celems.push(self.check_expr_move(e)?);
                }
                CheckedExprKind::ArrayLit {
                    elem_ty: elem_ty.clone(),
                    elems: celems,
                }
            }
            TypedExprKind::ArrayRepeat {
                elem_ty,
                value,
                len,
            } => CheckedExprKind::ArrayRepeat {
                elem_ty: elem_ty.clone(),
                value: Box::new(self.check_expr_move(value)?),
                len: *len,
            },
            TypedExprKind::Index {
                target,
                index,
                index_borrow,
                kind,
            } => return self.check_index_move(expr, target, index, *index_borrow, *kind),
            TypedExprKind::Var { id, name, mode } => {
                let moves_var = self.move_var(*id, expr.span)?;
                CheckedExprKind::Var {
                    id: *id,
                    name: name.clone(),
                    mode: *mode,
                    moves_var,
                }
            }
            TypedExprKind::Unary { op, expr: inner } => CheckedExprKind::Unary {
                op: *op,
                expr: Box::new(self.check_expr_move(inner)?),
            },
            TypedExprKind::Try {
                expr: inner,
                kind,
                ret_type,
            } => self.check_try_move(inner, *kind, ret_type)?,
            TypedExprKind::Binary {
                op,
                lhs,
                rhs,
                lhs_borrow,
                rhs_borrow,
            } => self.check_binary_move(*op, lhs, rhs, *lhs_borrow, *rhs_borrow)?,
            TypedExprKind::Call { callee, args } => self.check_call(callee, args, expr.span)?,
            TypedExprKind::FieldAccess {
                target,
                field_idx,
                field_name,
            } => return self.check_field_access_move(expr, target, *field_idx, field_name),
            TypedExprKind::Constructor {
                type_name,
                type_args,
                variant_idx,
                variant_name,
                args,
            } => self.check_constructor_move(type_name, type_args, *variant_idx, variant_name, args)?,
            TypedExprKind::Case {
                scrutinee,
                scrutinee_borrowed,
                scrutinee_var,
                arms,
            } => self.check_case(scrutinee, *scrutinee_borrowed, *scrutinee_var, arms)?,
            TypedExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => self.check_if(cond, then_branch, else_branch.as_deref())?,
            TypedExprKind::Block(b) => CheckedExprKind::Block(self.check_block(b)?),
            TypedExprKind::Spawn { captures, body } => self.check_spawn(captures, body)?,
            TypedExprKind::Closure {
                captures,
                params,
                ret_type,
                body,
            } => self.check_closure(captures, params, ret_type, body)?,
            TypedExprKind::OwnedClosure {
                captures,
                params,
                ret_type,
                body,
            } => self.check_owned_closure(captures, params, ret_type, body)?,
            TypedExprKind::OwnedClosureCall {
                callee,
                is_place,
                args,
            } => self.check_owned_closure_call(callee, *is_place, args, expr.span)?,
            TypedExprKind::ThreadScope { body } => {
                let outer_ids: Vec<VarId> = self.vars.keys().copied().collect();
                for id in &outer_ids {
                    if let Some(vs) = self.vars.get_mut(id) {
                        vs.scope_freeze_spans.push(expr.span);
                    }
                }
                let body_res = self.check_block(body);
                for id in &outer_ids {
                    if let Some(vs) = self.vars.get_mut(id) {
                        vs.scope_freeze_spans.pop();
                    }
                }
                CheckedExprKind::ThreadScope { body: body_res? }
            }
            TypedExprKind::Break => {
                self.note_loop_break();
                CheckedExprKind::Break {
                    drops: self.loop_live_drops(),
                }
            }
            TypedExprKind::Continue => {
                self.verify_loop_continue(expr.span)?;
                CheckedExprKind::Continue {
                    drops: self.loop_live_drops(),
                }
            }
            TypedExprKind::Return(value) => {
                let val_c = match value {
                    Some(v) => Some(Box::new(self.check_expr_move(v)?)),
                    None => None,
                };
                let drops = self.all_live_drops();
                for d in &drops {
                    if matches!(d.kind, DropKind::Var) {
                        if let Some(vs) = self.vars.get(&d.id) {
                            if matches!(vs.state, OwnershipState::MaybeMoved(_)) {
                                self.drop_flag_vars.insert(d.id);
                            }
                        }
                    }
                }
                CheckedExprKind::Return {
                    value: val_c,
                    drops,
                }
            }
        };
        Ok(CheckedExpr {
            kind,
            ty: expr.ty.clone(),
            span: expr.span,
        })
    }

    fn check_place_borrowed(
        &mut self,
        expr: &TypedExpr,
        mutable: bool,
    ) -> Result<CheckedExpr, Diagnostic> {
        match &expr.kind {
            TypedExprKind::Var { id, name, mode } => {
                self.check_borrow_var(*id, mutable, expr.span)?;
                Ok(CheckedExpr {
                    kind: CheckedExprKind::Var {
                        id: *id,
                        name: name.clone(),
                        mode: *mode,
                        moves_var: false,
                    },
                    ty: expr.ty.clone(),
                    span: expr.span,
                })
            }
            TypedExprKind::FieldAccess {
                target,
                field_idx,
                field_name,
            } => {
                let target_c = self.check_place_borrowed(target, mutable)?;
                Ok(CheckedExpr {
                    kind: CheckedExprKind::FieldAccess {
                        target: Box::new(target_c),
                        field_idx: *field_idx,
                        field_name: field_name.clone(),
                        drop_temp_target: false,
                    },
                    ty: expr.ty.clone(),
                    span: expr.span,
                })
            }
            TypedExprKind::Index {
                target,
                index,
                index_borrow,
                kind,
            } => {
                if matches!(kind, IndexKind::StringByte | IndexKind::StrViewByte) {
                    return Err(Diagnostic::new(
                        "cannot borrow byte of `String` or `StrView` as a place",
                        expr.span,
                    ));
                }
                if mutable && *kind == IndexKind::Slice {
                    return Err(Diagnostic::new(
                        "cannot mutably borrow element of immutable `Slice`",
                        expr.span,
                    ));
                }
                let target_c = self.check_place_borrowed(target, mutable)?;
                let idx_c = self.check_maybe_borrowed_operand(index, *index_borrow)?;
                let index_drop_temp = *index_borrow == Some(ArgPassMode::TempBorrow)
                    && !self.env.is_copy(&index.ty);
                Ok(CheckedExpr {
                    kind: CheckedExprKind::Index {
                        target: Box::new(target_c),
                        index: Box::new(idx_c),
                        index_borrow: *index_borrow,
                        index_drop_temp,
                        kind: *kind,
                        drop_temp_target: false,
                    },
                    ty: expr.ty.clone(),
                    span: expr.span,
                })
            }
            _ => Err(Diagnostic::new(
                "borrow must target a variable, record field, or container element",
                expr.span,
            )),
        }
    }

    fn check_maybe_borrowed_operand(
        &mut self,
        expr: &TypedExpr,
        borrow: Option<ArgPassMode>,
    ) -> Result<CheckedExpr, Diagnostic> {
        match borrow {
            Some(ArgPassMode::BorrowRef) => {
                if extract_typed_place(expr).is_some() {
                    self.check_place_borrowed(expr, false)
                } else {
                    self.check_expr_move(expr)
                }
            }
            _ => self.check_expr_move(expr),
        }
    }

    fn check_index_move(
        &mut self,
        expr: &TypedExpr,
        target: &TypedExpr,
        index: &TypedExpr,
        index_borrow: Option<ArgPassMode>,
        kind: IndexKind,
    ) -> Result<CheckedExpr, Diagnostic> {
        let ek = if matches!(kind, IndexKind::StringByte | IndexKind::StrViewByte) {
            let (target_c, drop_temp_target) = if extract_typed_place(target).is_some() {
                (self.check_place_borrowed(target, false)?, false)
            } else {
                (self.check_expr_move(target)?, true)
            };
            let idx_c = self.check_expr_move(index)?;
            CheckedExprKind::Index {
                target: Box::new(target_c),
                index: Box::new(idx_c),
                index_borrow,
                index_drop_temp: false,
                kind,
                drop_temp_target,
            }
        } else {
            if !self.env.is_copy(&expr.ty) {
                return Err(Diagnostic::new(
                    "cannot move owned element out of container; borrow with `&...` or use `clone(&...)` or `case &...`",
                    expr.span,
                ));
            }
            if extract_typed_place(expr).is_some() {
                return self.check_place_borrowed(expr, false);
            }
            let target_c = self.check_expr_move(target)?;
            let drop_temp_target = !self.env.is_copy(&target.ty);
            let idx_c = self.check_maybe_borrowed_operand(index, index_borrow)?;
            let index_drop_temp =
                index_borrow == Some(ArgPassMode::TempBorrow) && !self.env.is_copy(&index.ty);
            CheckedExprKind::Index {
                target: Box::new(target_c),
                index: Box::new(idx_c),
                index_borrow,
                index_drop_temp,
                kind,
                drop_temp_target,
            }
        };
        Ok(CheckedExpr {
            kind: ek,
            ty: expr.ty.clone(),
            span: expr.span,
        })
    }

    fn check_try_move(
        &mut self,
        inner: &TypedExpr,
        kind: TryKind,
        ret_type: &Type,
    ) -> Result<CheckedExprKind, Diagnostic> {
        let inner_c = self.check_expr_move(inner)?;
        let early_drops = self.all_live_drops();
        for d in &early_drops {
            if matches!(d.kind, DropKind::Var) {
                if let Some(vs) = self.vars.get(&d.id) {
                    if matches!(vs.state, OwnershipState::MaybeMoved(_)) {
                        self.drop_flag_vars.insert(d.id);
                    }
                }
            }
        }
        Ok(CheckedExprKind::Try {
            expr: Box::new(inner_c),
            kind,
            ret_type: ret_type.clone(),
            early_drops,
        })
    }

    fn check_binary_move(
        &mut self,
        op: BinaryOp,
        lhs: &TypedExpr,
        rhs: &TypedExpr,
        lhs_borrow: Option<ArgPassMode>,
        rhs_borrow: Option<ArgPassMode>,
    ) -> Result<CheckedExprKind, Diagnostic> {
        let lhs_c = self.check_maybe_borrowed_operand(lhs, lhs_borrow)?;
        let rhs_c = self.check_maybe_borrowed_operand(rhs, rhs_borrow)?;
        let lhs_drop_temp = lhs_borrow == Some(ArgPassMode::TempBorrow) && !self.env.is_copy(&lhs.ty);
        let rhs_drop_temp = rhs_borrow == Some(ArgPassMode::TempBorrow) && !self.env.is_copy(&rhs.ty);
        Ok(CheckedExprKind::Binary {
            op,
            lhs: Box::new(lhs_c),
            rhs: Box::new(rhs_c),
            lhs_borrow,
            rhs_borrow,
            lhs_drop_temp,
            rhs_drop_temp,
        })
    }

    fn check_constructor_move(
        &mut self,
        type_name: &str,
        type_args: &[Type],
        variant_idx: usize,
        variant_name: &str,
        args: &[TypedExpr],
    ) -> Result<CheckedExprKind, Diagnostic> {
        let mut cargs = Vec::with_capacity(args.len());
        for a in args {
            cargs.push(self.check_expr_move(a)?);
        }
        Ok(CheckedExprKind::Constructor {
            type_name: type_name.to_string(),
            type_args: type_args.to_vec(),
            variant_idx,
            variant_name: variant_name.to_string(),
            args: cargs,
        })
    }

    fn check_field_access_move(
        &mut self,
        expr: &TypedExpr,
        target: &TypedExpr,
        field_idx: usize,
        field_name: &str,
    ) -> Result<CheckedExpr, Diagnostic> {
        if let Some((root_id, _, _, _)) = extract_typed_place(expr) {
            self.ensure_var_usable(root_id, expr.span)?;
            if !self.env.is_copy(&expr.ty) {
                return Err(Diagnostic::new(
                    format!(
                        "cannot move owned field `{}` out of record; borrow it with `&` or use `clone(&...)` or `case`",
                        field_name
                    ),
                    expr.span,
                ));
            }
            return self.check_place_borrowed(expr, false);
        }
        if !self.env.is_copy(&expr.ty) {
            return Err(Diagnostic::new(
                format!(
                    "cannot move owned field `{}` out of temporary record; use `case` or bind the record first",
                    field_name
                ),
                expr.span,
            ));
        }
        let target_c = self.check_expr_move(target)?;
        let drop_temp_target = !self.env.is_copy(&target.ty);
        Ok(CheckedExpr {
            kind: CheckedExprKind::FieldAccess {
                target: Box::new(target_c),
                field_idx,
                field_name: field_name.to_string(),
                drop_temp_target,
            },
            ty: expr.ty.clone(),
            span: expr.span,
        })
    }

    fn check_call_aliasing(
        &self,
        callee: &Callee,
        args: &[TypedCallArg],
        call_span: Span,
    ) -> Result<(), Diagnostic> {
        self.check_call_aliasing_inner(callee, None, args, call_span)
    }

    fn check_call_aliasing_inner(
        &self,
        callee: &Callee,
        extra_mut_place: Option<&TypedExpr>,
        args: &[TypedCallArg],
        call_span: Span,
    ) -> Result<(), Diagnostic> {
        if let Callee::Builtin { kind, .. } = callee {
            if matches!(
                kind,
                BuiltinFn::StrAsView
                    | BuiltinFn::StrView
                    | BuiltinFn::StrTrim
                    | BuiltinFn::StrTrimStart
                    | BuiltinFn::StrTrimEnd
                    | BuiltinFn::StrStripPrefix
                    | BuiltinFn::StrStripSuffix
                    | BuiltinFn::PathDirname
                    | BuiltinFn::PathBasename
                    | BuiltinFn::PathStem
                    | BuiltinFn::PathExt
                    | BuiltinFn::VecAsSlice
                    | BuiltinFn::VecSlice
                    | BuiltinFn::ArrAsSlice
                    | BuiltinFn::ArrSlice
                    | BuiltinFn::ArenaStr
                    | BuiltinFn::ArenaSlice
                    | BuiltinFn::SliceSub
            ) {
                if let Some(arg0) = args.first() {
                    let is_temp = if matches!(
                        kind,
                        BuiltinFn::StrView
                            | BuiltinFn::StrTrim
                            | BuiltinFn::StrTrimStart
                            | BuiltinFn::StrTrimEnd
                            | BuiltinFn::StrStripPrefix
                            | BuiltinFn::StrStripSuffix
                            | BuiltinFn::PathDirname
                            | BuiltinFn::PathBasename
                            | BuiltinFn::PathStem
                            | BuiltinFn::PathExt
                            | BuiltinFn::SliceSub
                    ) {
                        arg0.pass_mode == ArgPassMode::TempBorrow
                    } else {
                        extract_typed_place(&arg0.expr).is_none()
                    };
                    if is_temp {
                        return Err(Diagnostic::new(
                            "cannot create a view from a temporary value; bind it to a variable first",
                            arg0.span,
                        ));
                    }
                }
            }
        }
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum UseKind {
            CopyMove,
            Ref,
            Mut,
            Move,
        }
        let mut seen: Vec<(VarId, Vec<usize>, UseKind, Span, String)> = Vec::new();
        let mut check_and_push = |id: VarId,
                                  path: Vec<usize>,
                                  kind: UseKind,
                                  span: Span,
                                  name: String|
         -> Result<(), Diagnostic> {
            for (prev_id, prev_path, prev_kind, prev_span, _) in &seen {
                if *prev_id == id
                    && (path.starts_with(prev_path) || prev_path.starts_with(&path))
                    && (kind == UseKind::Mut
                        || *prev_kind == UseKind::Mut
                        || (kind == UseKind::Move && *prev_kind == UseKind::Ref)
                        || (*prev_kind == UseKind::Move && kind == UseKind::Ref))
                {
                    return Err(Diagnostic::new(
                        format!(
                            "cannot borrow `{}` as `mut` while it or an overlapping field is also used in the same call",
                            name
                        ),
                        span,
                    )
                    .with_note("conflicting argument here", *prev_span)
                    .with_help("split the call or pass a `clone(&...)` copy for one of the arguments"));
                }
            }
            seen.push((id, path, kind, span, name));
            Ok(())
        };
        if let Some(callee_place) = extra_mut_place {
            if let Some((id, name, _, path)) = extract_typed_place(callee_place) {
                self.ensure_var_usable(id, callee_place.span)?;
                check_and_push(id, path, UseKind::Mut, callee_place.span, name)?;
            }
        }
        if let Callee::ClosureVar { id, name, .. } = callee {
            self.ensure_var_usable(*id, call_span)?;
            check_and_push(*id, Vec::new(), UseKind::Mut, call_span, name.clone())?;
        }
        for a in args {
            if let TypedExprKind::Closure { captures, .. } = &a.expr.kind {
                for cap in captures {
                    let uk = match cap.capture_mode {
                        ClosureCaptureMode::Move => UseKind::Move,
                        ClosureCaptureMode::Mut => UseKind::Mut,
                        ClosureCaptureMode::Ref => UseKind::Ref,
                    };
                    check_and_push(cap.outer_id, Vec::new(), uk, cap.span, cap.name.clone())?;
                    if cap.ty.is_view() {
                        if let Some(sources) = self.view_sources.get(&cap.outer_id) {
                            for (src_id, src_path, src_name) in sources {
                                check_and_push(
                                    *src_id,
                                    src_path.clone(),
                                    UseKind::Ref,
                                    cap.span,
                                    src_name.clone(),
                                )?;
                            }
                        }
                    }
                }
                continue;
            }
            if a.expr.ty.is_fn() {
                if let TypedExprKind::Var { id, name, .. } = &a.expr.kind {
                    check_and_push(*id, Vec::new(), UseKind::Mut, a.span, name.clone())?;
                }
                continue;
            }
            if a.expr.ty.is_view() {
                for (src_id, src_path, src_name) in self.collect_view_sources(&a.expr) {
                    check_and_push(src_id, src_path, UseKind::Ref, a.span, src_name)?;
                }
            }
            if let Some((id, name, _, path)) = extract_typed_place(&a.expr) {
                let kind = match a.pass_mode {
                    ArgPassMode::BorrowMut => UseKind::Mut,
                    ArgPassMode::BorrowRef => UseKind::Ref,
                    ArgPassMode::Move => {
                        if self.env.is_copy(&a.expr.ty) {
                            UseKind::CopyMove
                        } else {
                            UseKind::Move
                        }
                    }
                    ArgPassMode::TempBorrow => {
                        if self.env.is_copy(&a.expr.ty) {
                            continue;
                        } else {
                            UseKind::Ref
                        }
                    }
                };
                check_and_push(id, path, kind, a.span, name)?;
            }
        }
        Ok(())
    }

    fn check_call(
        &mut self,
        callee: &Callee,
        args: &[TypedCallArg],
        call_span: Span,
    ) -> Result<CheckedExprKind, Diagnostic> {
        self.check_call_aliasing(callee, args, call_span)?;
        let cargs = self.check_call_args_list(args)?;
        Ok(CheckedExprKind::Call {
            callee: callee.clone(),
            args: cargs,
        })
    }

    fn check_call_args_list(
        &mut self,
        args: &[TypedCallArg],
    ) -> Result<Vec<CheckedCallArg>, Diagnostic> {
        let mut cargs = Vec::with_capacity(args.len());
        for a in args {
            let expr_c = match a.pass_mode {
                ArgPassMode::Move | ArgPassMode::TempBorrow => self.check_expr_move(&a.expr)?,
                ArgPassMode::BorrowRef => {
                    if extract_typed_place(&a.expr).is_some() {
                        self.check_place_borrowed(&a.expr, false)?
                    } else {
                        self.check_expr_move(&a.expr)?
                    }
                }
                ArgPassMode::BorrowMut => {
                    if extract_typed_place(&a.expr).is_some() {
                        self.check_place_borrowed(&a.expr, true)?
                    } else {
                        return Err(Diagnostic::new(
                            "`mut` borrow must target a variable or record field",
                            a.span,
                        ));
                    }
                }
            };
            let drop_temp =
                a.pass_mode == ArgPassMode::TempBorrow && !self.env.is_copy(&a.expr.ty);
            cargs.push(CheckedCallArg {
                expr: expr_c,
                pass_mode: a.pass_mode,
                deref_box: a.deref_box,
                view_coercion: a.view_coercion,
                param_mode: a.param_mode,
                drop_temp,
                span: a.span,
            });
        }
        Ok(cargs)
    }

    fn check_owned_closure_call(
        &mut self,
        callee: &TypedExpr,
        is_place: bool,
        args: &[TypedCallArg],
        call_span: Span,
    ) -> Result<CheckedExprKind, Diagnostic> {
        let dummy_callee = Callee::User {
            name: String::new(),
            type_args: Vec::new(),
        };
        self.check_call_aliasing_inner(
            &dummy_callee,
            if is_place { Some(callee) } else { None },
            args,
            call_span,
        )?;
        let (callee_c, drop_temp_callee) = if is_place {
            (self.check_place_borrowed(callee, true)?, false)
        } else {
            (self.check_expr_move(callee)?, !self.env.is_copy(&callee.ty))
        };
        let cargs = self.check_call_args_list(args)?;
        Ok(CheckedExprKind::OwnedClosureCall {
            callee: Box::new(callee_c),
            is_place,
            drop_temp_callee,
            args: cargs,
        })
    }

    fn check_spawn(
        &mut self,
        captures: &[TypedSpawnCapture],
        body: &TypedBlock,
    ) -> Result<CheckedExprKind, Diagnostic> {
        let mut checked_captures = Vec::with_capacity(captures.len());
        let mut capture_mutables = Vec::with_capacity(captures.len());
        for cap in captures {
            let (moves_outer, outer_mutable) = match cap.capture_mode {
                CaptureMode::Move => {
                    self.ensure_var_usable(cap.outer_id, cap.span)?;
                    let outer_mutable = self.vars[&cap.outer_id].mutable;
                    let moves = self.move_var(cap.outer_id, cap.span)?;
                    (moves, outer_mutable)
                }
                CaptureMode::Copy => {
                    self.ensure_var_usable(cap.outer_id, cap.span)?;
                    let outer_mutable = self.vars[&cap.outer_id].mutable;
                    (false, outer_mutable)
                }
                CaptureMode::Ref => {
                    self.check_borrow_var(cap.outer_id, false, cap.span)?;
                    (false, false)
                }
            };
            capture_mutables.push(outer_mutable);
            checked_captures.push(CheckedSpawnCapture {
                outer_id: cap.outer_id,
                inner_id: cap.inner_id,
                name: cap.name.clone(),
                ty: cap.ty.clone(),
                outer_mode: cap.outer_mode,
                capture_mode: cap.capture_mode,
                moves_outer,
                span: cap.span,
            });
        }

        let mut inner_bc = BorrowChecker {
            env: self.env,
            vars: HashMap::new(),
            scopes: Vec::new(),
            drop_flag_vars: HashSet::new(),
            loop_outer_cutoff: None,
            defer_outer_cutoff: None,
            defer_span: None,
            loop_scope_depths: Vec::new(),
            loop_frames: Vec::new(),
            view_sources: HashMap::new(),
            current_depth: 0,
            next_synth_id: self.next_synth_id,
        };
        inner_bc.push_scope();
        for (cap, &outer_mutable) in checked_captures.iter().zip(capture_mutables.iter()) {
            match cap.capture_mode {
                CaptureMode::Move => {
                    inner_bc.add_var(
                        cap.inner_id,
                        cap.name.clone(),
                        cap.ty.clone(),
                        outer_mutable,
                        ParamMode::Owned,
                        cap.span,
                    );
                }
                CaptureMode::Copy => {
                    inner_bc.add_var(
                        cap.inner_id,
                        cap.name.clone(),
                        cap.ty.clone(),
                        false,
                        ParamMode::Owned,
                        cap.span,
                    );
                }
                CaptureMode::Ref => {
                    inner_bc.add_var(
                        cap.inner_id,
                        cap.name.clone(),
                        cap.ty.clone(),
                        false,
                        ParamMode::Ref,
                        cap.span,
                    );
                }
            }
        }
        let body_c = inner_bc.check_block(body)?;
        let capture_end_drops = inner_bc.pop_scope_drops();
        let inner_drop_flags = inner_bc.drop_flag_vars;
        self.next_synth_id = inner_bc.next_synth_id;

        Ok(CheckedExprKind::Spawn {
            mono_id: 0,
            captures: checked_captures,
            body: body_c,
            capture_end_drops,
            drop_flag_vars: inner_drop_flags,
        })
    }

    fn check_closure(
        &mut self,
        captures: &[TypedClosureCapture],
        params: &[TypedParam],
        ret_type: &Type,
        body: &TypedBlock,
    ) -> Result<CheckedExprKind, Diagnostic> {
        let mut checked_captures = Vec::with_capacity(captures.len());
        for cap in captures {
            match cap.capture_mode {
                ClosureCaptureMode::Move => {
                    self.move_var(cap.outer_id, cap.span)?;
                }
                ClosureCaptureMode::Mut => {
                    if cap.ty.is_fn() {
                        self.ensure_var_usable(cap.outer_id, cap.span)?;
                    } else {
                        self.check_borrow_var(cap.outer_id, true, cap.span)?;
                    }
                }
                ClosureCaptureMode::Ref => {
                    self.check_borrow_var(cap.outer_id, false, cap.span)?;
                }
            }
            checked_captures.push(CheckedClosureCapture {
                outer_id: cap.outer_id,
                inner_id: cap.inner_id,
                name: cap.name.clone(),
                ty: cap.ty.clone(),
                outer_mode: cap.outer_mode,
                capture_mode: cap.capture_mode,
                span: cap.span,
            });
        }

        let mut inner_bc = BorrowChecker {
            env: self.env,
            vars: HashMap::new(),
            scopes: Vec::new(),
            drop_flag_vars: HashSet::new(),
            loop_outer_cutoff: None,
            defer_outer_cutoff: None,
            defer_span: None,
            loop_scope_depths: Vec::new(),
            loop_frames: Vec::new(),
            view_sources: HashMap::new(),
            current_depth: 0,
            next_synth_id: self.next_synth_id,
        };
        inner_bc.push_scope();
        for cap in &checked_captures {
            let (mutable, mode) = match cap.capture_mode {
                ClosureCaptureMode::Move => {
                    let outer_mut = self.vars.get(&cap.outer_id).is_some_and(|v| v.mutable);
                    (outer_mut, ParamMode::Owned)
                }
                ClosureCaptureMode::Mut => (true, ParamMode::Mut),
                ClosureCaptureMode::Ref => (false, ParamMode::Ref),
            };
            inner_bc.add_var(
                cap.inner_id,
                cap.name.clone(),
                cap.ty.clone(),
                mutable,
                mode,
                cap.span,
            );
        }
        for p in params {
            inner_bc.add_var(
                p.id,
                p.name.clone(),
                p.ty.clone(),
                p.mode == ParamMode::Mut,
                p.mode,
                p.span,
            );
        }
        let body_c = inner_bc.check_block(body)?;
        let param_end_drops = inner_bc.pop_scope_drops();
        let inner_drop_flags = inner_bc.drop_flag_vars;
        self.next_synth_id = inner_bc.next_synth_id;

        Ok(CheckedExprKind::Closure {
            mono_id: 0,
            captures: checked_captures,
            params: params.to_vec(),
            ret_type: ret_type.clone(),
            body: body_c,
            param_end_drops,
            drop_flag_vars: inner_drop_flags,
        })
    }

    fn check_owned_closure(
        &mut self,
        captures: &[TypedOwnedClosureCapture],
        params: &[TypedParam],
        ret_type: &Type,
        body: &TypedBlock,
    ) -> Result<CheckedExprKind, Diagnostic> {
        let mut checked_captures = Vec::with_capacity(captures.len());
        for cap in captures {
            let moves_outer = match cap.capture_mode {
                CaptureMode::Move => {
                    self.ensure_var_usable(cap.outer_id, cap.span)?;
                    self.move_var(cap.outer_id, cap.span)?
                }
                CaptureMode::Copy => {
                    self.ensure_var_usable(cap.outer_id, cap.span)?;
                    false
                }
                CaptureMode::Ref => {
                    self.check_borrow_var(cap.outer_id, false, cap.span)?;
                    false
                }
            };
            checked_captures.push(CheckedOwnedClosureCapture {
                outer_id: cap.outer_id,
                inner_id: cap.inner_id,
                name: cap.name.clone(),
                ty: cap.ty.clone(),
                outer_mode: cap.outer_mode,
                capture_mode: cap.capture_mode,
                mutable: cap.mutable,
                moves_outer,
                span: cap.span,
            });
        }

        let mut inner_bc = BorrowChecker {
            env: self.env,
            vars: HashMap::new(),
            scopes: Vec::new(),
            drop_flag_vars: HashSet::new(),
            loop_outer_cutoff: None,
            defer_outer_cutoff: None,
            defer_span: None,
            loop_scope_depths: Vec::new(),
            loop_frames: Vec::new(),
            view_sources: HashMap::new(),
            current_depth: 0,
            next_synth_id: self.next_synth_id,
        };
        inner_bc.push_scope();
        for cap in &checked_captures {
            let mode = if cap.mutable {
                ParamMode::Mut
            } else {
                ParamMode::Ref
            };
            inner_bc.add_var(
                cap.inner_id,
                cap.name.clone(),
                cap.ty.clone(),
                cap.mutable,
                mode,
                cap.span,
            );
        }
        for p in params {
            inner_bc.add_var(
                p.id,
                p.name.clone(),
                p.ty.clone(),
                p.mode == ParamMode::Mut,
                p.mode,
                p.span,
            );
        }
        let body_c = inner_bc.check_block(body)?;
        let mut param_end_drops = inner_bc.pop_scope_drops();
        let cap_ids: HashSet<VarId> = checked_captures.iter().map(|c| c.inner_id).collect();
        param_end_drops.retain(|d| !cap_ids.contains(&d.id));
        let inner_drop_flags = inner_bc.drop_flag_vars;
        self.next_synth_id = inner_bc.next_synth_id;

        Ok(CheckedExprKind::OwnedClosure {
            mono_id: 0,
            captures: checked_captures,
            params: params.to_vec(),
            ret_type: ret_type.clone(),
            body: body_c,
            param_end_drops,
            drop_flag_vars: inner_drop_flags,
        })
    }

    fn check_case(
        &mut self,
        scrutinee: &TypedExpr,
        scrutinee_borrowed: bool,
        scrutinee_var: Option<VarId>,
        arms: &[TypedCaseArm],
    ) -> Result<CheckedExprKind, Diagnostic> {
        let mut scrutinee_moves_var = None;
        let scrut_c = if scrutinee_borrowed {
            if extract_typed_place(scrutinee).is_some() {
                self.check_place_borrowed(scrutinee, false)?
            } else {
                self.check_expr_move(scrutinee)?
            }
        } else {
            if let TypedExprKind::Var { id, .. } = &scrutinee.kind {
                if !self.env.is_copy(&scrutinee.ty) {
                    scrutinee_moves_var = Some(*id);
                }
            }
            self.check_expr_move(scrutinee)?
        };

        if scrutinee_borrowed {
            if let Some(vid) = scrutinee_var {
                if let Some(vs) = self.vars.get_mut(&vid) {
                    vs.case_freeze_spans.push(scrutinee.span);
                }
            }
        }

        let base_vars = self.vars.clone();

        let mut arm_results = Vec::with_capacity(arms.len());
        let mut post_states: Vec<(Option<HashMap<VarId, VarState>>, &str, Span)> =
            Vec::with_capacity(arms.len());

        for arm in arms {
            self.vars = base_vars.clone();
            self.push_scope();
            self.current_depth += 1;
            let arm_depth = self.current_depth;
            let res: Result<(CheckedPattern, CheckedExpr, bool), Diagnostic> = (|| {
                let cpat = self.bind_pattern(&arm.pattern, scrutinee_borrowed)?;
                let cbody = self.check_expr_move(&arm.body)?;
                let diverged = expr_diverges(&cbody);
                if !diverged {
                    self.reject_escaping_view(&arm.body, arm_depth, arm.body.span)?;
                }
                Ok((cpat, cbody, diverged))
            })();
            self.current_depth -= 1;
            let (cpat, cbody, diverged) = match res {
                Ok(v) => v,
                Err(e) => {
                    self.discard_diverged_scope();
                    return Err(e);
                }
            };
            let end_drops = if diverged {
                self.discard_diverged_scope();
                Vec::new()
            } else {
                self.pop_scope_drops()
            };

            if diverged {
                post_states.push((None, "this `case` arm", arm.span));
            } else {
                post_states.push((Some(self.vars.clone()), "this `case` arm", arm.span));
            }
            arm_results.push(CheckedCaseArm {
                pattern: cpat,
                body: cbody,
                end_drops,
                span: arm.span,
            });
        }

        self.merge_branch_states(base_vars, &post_states);

        if scrutinee_borrowed {
            if let Some(vid) = scrutinee_var {
                if let Some(vs) = self.vars.get_mut(&vid) {
                    vs.case_freeze_spans.pop();
                }
            }
        }

        Ok(CheckedExprKind::Case {
            scrutinee: Box::new(scrut_c),
            scrutinee_borrowed,
            scrutinee_moves_var,
            arms: arm_results,
        })
    }

    fn check_if(
        &mut self,
        cond: &TypedExpr,
        then_branch: &TypedBlock,
        else_branch: Option<&TypedExpr>,
    ) -> Result<CheckedExprKind, Diagnostic> {
        let cond_c = self.check_expr_move(cond)?;
        let base_vars = self.vars.clone();

        let then_c = self.check_block(then_branch)?;
        let post_then = if block_diverges(&then_c) {
            None
        } else {
            Some(self.vars.clone())
        };

        let (else_c, post_else, else_label, else_span) = if let Some(eb) = else_branch {
            self.vars = base_vars.clone();
            let ec = self.check_expr_move(eb)?;
            let pe = if expr_diverges(&ec) {
                None
            } else {
                Some(self.vars.clone())
            };
            (Some(Box::new(ec)), pe, "`else` branch", eb.span)
        } else {
            (
                None,
                Some(base_vars.clone()),
                "missing `else` branch (when condition is `False`)",
                cond.span,
            )
        };

        self.merge_branch_states(
            base_vars,
            &[
                (post_then, "`if` branch", then_branch.span),
                (post_else, else_label, else_span),
            ],
        );

        Ok(CheckedExprKind::If {
            cond: Box::new(cond_c),
            then_branch: then_c,
            else_branch: else_c,
        })
    }

    fn merge_branch_states(
        &mut self,
        base_vars: HashMap<VarId, VarState>,
        post_states: &[(Option<HashMap<VarId, VarState>>, &str, Span)],
    ) {
        let tracked_outer_ids: Vec<VarId> = base_vars.keys().copied().collect();
        self.vars = base_vars;
        let non_div: Vec<(&HashMap<VarId, VarState>, &str, Span)> = post_states
            .iter()
            .filter_map(|(s, label, sp)| s.as_ref().map(|m| (m, *label, *sp)))
            .collect();

        if non_div.is_empty() {
            return;
        }
        for id in tracked_outer_ids {
            let mut any_owned = false;
            let mut any_moved_span: Option<Span> = None;
            let mut all_moved = true;
            let mut first_unreassigned: Option<(String, Span)> = None;

            for (st_map, branch_label, branch_span) in &non_div {
                if let Some(vs) = st_map.get(&id) {
                    match vs.state {
                        OwnershipState::Owned => {
                            any_owned = true;
                            all_moved = false;
                        }
                        OwnershipState::Moved(sp) => {
                            if any_moved_span.is_none() {
                                any_moved_span = Some(sp);
                            }
                            if first_unreassigned.is_none() {
                                first_unreassigned = Some(
                                    vs.unreassigned_path.clone().unwrap_or_else(|| {
                                        (
                                            format!("{} does not reassign `{}`", branch_label, vs.name),
                                            *branch_span,
                                        )
                                    }),
                                );
                            }
                        }
                        OwnershipState::MaybeMoved(sp) => {
                            all_moved = false;
                            if any_moved_span.is_none() {
                                any_moved_span = Some(sp);
                            }
                            if first_unreassigned.is_none() {
                                first_unreassigned = Some(
                                    vs.unreassigned_path.clone().unwrap_or_else(|| {
                                        (
                                            format!("{} does not reassign `{}`", branch_label, vs.name),
                                            *branch_span,
                                        )
                                    }),
                                );
                            }
                        }
                        OwnershipState::SharedBorrow | OwnershipState::MutBorrow => {
                            all_moved = false;
                        }
                    }
                }
            }

            if let Some(vs) = self.vars.get_mut(&id) {
                if all_moved {
                    if let Some(sp) = any_moved_span {
                        vs.state = OwnershipState::Moved(sp);
                        vs.unreassigned_path = first_unreassigned;
                    }
                } else if any_owned && any_moved_span.is_some() {
                    vs.state = OwnershipState::MaybeMoved(any_moved_span.unwrap());
                    vs.unreassigned_path = first_unreassigned;
                    self.drop_flag_vars.insert(id);
                } else if let Some(sp) = any_moved_span {
                    if matches!(vs.state, OwnershipState::Owned | OwnershipState::MaybeMoved(_)) {
                        vs.state = OwnershipState::MaybeMoved(sp);
                        vs.unreassigned_path = first_unreassigned;
                        self.drop_flag_vars.insert(id);
                    }
                } else if any_owned {
                    vs.state = OwnershipState::Owned;
                    vs.unreassigned_path = None;
                } else if matches!(vs.state, OwnershipState::Owned) {
                    vs.unreassigned_path = None;
                }
            }
        }
    }

    fn bind_pattern(&mut self, pat: &TypedPattern, borrowed: bool) -> Result<CheckedPattern, Diagnostic> {
        self.bind_pattern_inner(pat, borrowed, true)
    }

    fn bind_pattern_inner(
        &mut self,
        pat: &TypedPattern,
        borrowed: bool,
        register_vars: bool,
    ) -> Result<CheckedPattern, Diagnostic> {
        let kind = match &pat.kind {
            TypedPatternKind::Wildcard => {
                let drop_temp_id = if !borrowed && !self.env.is_copy(&pat.ty) {
                    Some(self.fresh_synth_id())
                } else {
                    None
                };
                CheckedPatternKind::Wildcard { drop_temp_id }
            }
            TypedPatternKind::Var { id, name, mode } => {
                if register_vars {
                    self.add_var(*id, name.clone(), pat.ty.clone(), false, *mode, pat.span);
                }
                CheckedPatternKind::Var {
                    id: *id,
                    name: name.clone(),
                    mode: *mode,
                }
            }
            TypedPatternKind::Int(v) => CheckedPatternKind::Int(*v),
            TypedPatternKind::IntRange {
                start,
                end,
                inclusive,
            } => CheckedPatternKind::IntRange {
                start: *start,
                end: *end,
                inclusive: *inclusive,
            },
            TypedPatternKind::Bool(v) => CheckedPatternKind::Bool(*v),
            TypedPatternKind::Nil => CheckedPatternKind::Nil,
            TypedPatternKind::Or(alts) => {
                let mut calts = Vec::with_capacity(alts.len());
                for (i, alt) in alts.iter().enumerate() {
                    calts.push(self.bind_pattern_inner(alt, borrowed, register_vars && i == 0)?);
                }
                CheckedPatternKind::Or(calts)
            }
            TypedPatternKind::Constructor {
                type_name,
                type_args,
                variant_idx,
                variant_name,
                args,
                borrowed: pat_borrowed,
            } => {
                let mut cargs = Vec::with_capacity(args.len());
                for a in args {
                    cargs.push(self.bind_pattern_inner(a, *pat_borrowed, register_vars)?);
                }
                CheckedPatternKind::Constructor {
                    type_name: type_name.clone(),
                    type_args: type_args.clone(),
                    variant_idx: *variant_idx,
                    variant_name: variant_name.clone(),
                    args: cargs,
                    borrowed: *pat_borrowed,
                }
            }
        };
        Ok(CheckedPattern {
            kind,
            ty: pat.ty.clone(),
            span: pat.span,
        })
    }

    fn check_defer(&mut self, expr: &TypedExpr) -> Result<(), Diagnostic> {
        let outer_ids: HashSet<VarId> = self.vars.keys().copied().collect();
        let prev_defer_cutoff = self.defer_outer_cutoff.clone();
        let prev_defer_span = self.defer_span;
        self.defer_outer_cutoff = Some(outer_ids.clone());
        self.defer_span = Some(expr.span);
        let expr_res = self.check_expr_move(expr);
        self.defer_outer_cutoff = prev_defer_cutoff;
        self.defer_span = prev_defer_span;
        let expr_c = expr_res?;

        let mut used = HashSet::new();
        collect_used_vars_in_expr(&expr_c, &mut used);
        let mut to_pin = HashSet::new();
        for id in &used {
            if outer_ids.contains(id) && self.vars.get(id).is_some_and(|vs| !vs.is_copy) {
                to_pin.insert(*id);
            }
            if let Some(sources) = self.view_sources.get(id) {
                for (src_id, _, _) in sources {
                    if outer_ids.contains(src_id)
                        && self.vars.get(src_id).is_some_and(|vs| !vs.is_copy)
                    {
                        to_pin.insert(*src_id);
                    }
                }
            }
        }
        let mut pinned_vars: Vec<VarId> = to_pin.into_iter().collect();
        pinned_vars.sort_by_key(|id| id.0);
        for id in &pinned_vars {
            if let Some(vs) = self.vars.get_mut(id) {
                vs.defer_pin_spans.push(expr.span);
            }
        }
        let drop_result = !self.env.is_copy(&expr_c.ty);
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(ScopeEntry::Defer {
                expr: expr_c,
                drop_result,
                pinned_vars,
            });
        }
        Ok(())
    }
}

fn collect_used_vars_in_drops(drops: &[DropTarget], out: &mut HashSet<VarId>) {
    for d in drops {
        match &d.kind {
            DropKind::Var => {
                out.insert(d.id);
            }
            DropKind::OwnedVecSlice { idx_id, .. } => {
                out.insert(d.id);
                out.insert(*idx_id);
            }
            DropKind::Defer { expr, .. } => {
                collect_used_vars_in_expr(expr, out);
            }
        }
    }
}

fn collect_used_vars_in_block(block: &CheckedBlock, out: &mut HashSet<VarId>) {
    for s in &block.stmts {
        match s {
            CheckedStmt::Let { value, .. } => collect_used_vars_in_expr(value, out),
            CheckedStmt::Assign {
                target_id,
                steps,
                value,
                ..
            } => {
                out.insert(*target_id);
                for s in steps {
                    if let CheckedPlaceStep::Index { index, .. } = s {
                        collect_used_vars_in_expr(index, out);
                    }
                }
                collect_used_vars_in_expr(value, out);
            }
            CheckedStmt::While { cond, body, .. } => {
                collect_used_vars_in_expr(cond, out);
                collect_used_vars_in_block(body, out);
            }
            CheckedStmt::ForRange {
                start, end, body, ..
            } => {
                collect_used_vars_in_expr(start, out);
                collect_used_vars_in_expr(end, out);
                collect_used_vars_in_block(body, out);
            }
            CheckedStmt::ForVec { iter, body, .. } => {
                collect_used_vars_in_expr(iter, out);
                collect_used_vars_in_block(body, out);
            }
            CheckedStmt::Expr { expr, .. } => collect_used_vars_in_expr(expr, out),
        }
    }
    if let Some(t) = &block.tail {
        collect_used_vars_in_expr(t, out);
    }
    collect_used_vars_in_drops(&block.end_drops, out);
}

fn collect_used_vars_in_expr(expr: &CheckedExpr, out: &mut HashSet<VarId>) {
    match &expr.kind {
        CheckedExprKind::Var { id, .. } => {
            out.insert(*id);
        }
        CheckedExprKind::ArrayLit { elems, .. } => {
            for e in elems {
                collect_used_vars_in_expr(e, out);
            }
        }
        CheckedExprKind::ArrayRepeat { value, .. } => {
            collect_used_vars_in_expr(value, out);
        }
        CheckedExprKind::Index { target, index, .. } => {
            collect_used_vars_in_expr(target, out);
            collect_used_vars_in_expr(index, out);
        }
        CheckedExprKind::Unary { expr: inner, .. }
        | CheckedExprKind::FieldAccess { target: inner, .. } => {
            collect_used_vars_in_expr(inner, out);
        }
        CheckedExprKind::Try {
            expr: inner,
            early_drops,
            ..
        } => {
            collect_used_vars_in_expr(inner, out);
            collect_used_vars_in_drops(early_drops, out);
        }
        CheckedExprKind::Binary { lhs, rhs, .. } => {
            collect_used_vars_in_expr(lhs, out);
            collect_used_vars_in_expr(rhs, out);
        }
        CheckedExprKind::Call { callee, args } => {
            if let Callee::ClosureVar { id, .. } = callee {
                out.insert(*id);
            }
            for a in args {
                collect_used_vars_in_expr(&a.expr, out);
            }
        }
        CheckedExprKind::Constructor { args, .. } => {
            for a in args {
                collect_used_vars_in_expr(a, out);
            }
        }
        CheckedExprKind::Case {
            scrutinee, arms, ..
        } => {
            collect_used_vars_in_expr(scrutinee, out);
            for arm in arms {
                collect_used_vars_in_expr(&arm.body, out);
                collect_used_vars_in_drops(&arm.end_drops, out);
            }
        }
        CheckedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_used_vars_in_expr(cond, out);
            collect_used_vars_in_block(then_branch, out);
            if let Some(eb) = else_branch {
                collect_used_vars_in_expr(eb, out);
            }
        }
        CheckedExprKind::Block(b) | CheckedExprKind::ThreadScope { body: b } => {
            collect_used_vars_in_block(b, out);
        }
        CheckedExprKind::Spawn { captures, body, .. } => {
            for cap in captures {
                out.insert(cap.outer_id);
            }
            collect_used_vars_in_block(body, out);
        }
        CheckedExprKind::Closure { captures, body, .. } => {
            for cap in captures {
                out.insert(cap.outer_id);
            }
            collect_used_vars_in_block(body, out);
        }
        CheckedExprKind::OwnedClosure { captures, body, .. } => {
            for cap in captures {
                out.insert(cap.outer_id);
            }
            collect_used_vars_in_block(body, out);
        }
        CheckedExprKind::OwnedClosureCall { callee, args, .. } => {
            collect_used_vars_in_expr(callee, out);
            for a in args {
                collect_used_vars_in_expr(&a.expr, out);
            }
        }
        CheckedExprKind::Return { value: Some(v), .. } => {
            collect_used_vars_in_expr(v, out);
        }
        CheckedExprKind::Int(_)
        | CheckedExprKind::Float(_)
        | CheckedExprKind::Bool(_)
        | CheckedExprKind::Nil
        | CheckedExprKind::String(_)
        | CheckedExprKind::StrViewLit(_)
        | CheckedExprKind::Break { .. }
        | CheckedExprKind::Continue { .. }
        | CheckedExprKind::Return { value: None, .. } => {}
    }
}

pub(crate) fn expr_diverges(expr: &CheckedExpr) -> bool {
    match &expr.kind {
        CheckedExprKind::Break { .. }
        | CheckedExprKind::Continue { .. }
        | CheckedExprKind::Return { .. } => true,
        CheckedExprKind::Block(b) | CheckedExprKind::ThreadScope { body: b } => block_diverges(b),
        CheckedExprKind::Case {
            scrutinee, arms, ..
        } => expr_diverges(scrutinee) || arms.iter().all(|a| expr_diverges(&a.body)),
        CheckedExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expr_diverges(cond)
                || (block_diverges(then_branch)
                    && else_branch.as_ref().is_some_and(|e| expr_diverges(e)))
        }
        CheckedExprKind::Unary { expr: inner, .. }
        | CheckedExprKind::FieldAccess { target: inner, .. }
        | CheckedExprKind::Try { expr: inner, .. } => expr_diverges(inner),
        CheckedExprKind::Binary { op, lhs, rhs, .. } => {
            expr_diverges(lhs)
                || (!matches!(op, BinaryOp::And | BinaryOp::Or) && expr_diverges(rhs))
        }
        CheckedExprKind::ArrayLit { elems, .. } => elems.iter().any(expr_diverges),
        CheckedExprKind::ArrayRepeat { value, .. } => expr_diverges(value),
        CheckedExprKind::Index { target, index, .. } => {
            expr_diverges(target) || expr_diverges(index)
        }
        CheckedExprKind::Call { args, .. } => args.iter().any(|a| expr_diverges(&a.expr)),
        CheckedExprKind::OwnedClosureCall { callee, args, .. } => {
            expr_diverges(callee) || args.iter().any(|a| expr_diverges(&a.expr))
        }
        CheckedExprKind::Constructor { args, .. } => args.iter().any(expr_diverges),
        _ => false,
    }
}

pub(crate) fn stmt_diverges(stmt: &CheckedStmt) -> bool {
    match stmt {
        CheckedStmt::Let { value, .. } | CheckedStmt::Expr { expr: value, .. } => {
            expr_diverges(value)
        }
        CheckedStmt::Assign { steps, value, .. } => {
            expr_diverges(value)
                || steps.iter().any(|s| {
                    matches!(s, CheckedPlaceStep::Index { index, .. } if expr_diverges(index))
                })
        }
        CheckedStmt::While { cond, .. } => expr_diverges(cond),
        CheckedStmt::ForRange { start, end, .. } => {
            expr_diverges(start) || expr_diverges(end)
        }
        CheckedStmt::ForVec { iter, .. } => expr_diverges(iter),
    }
}

pub(crate) fn block_diverges(block: &CheckedBlock) -> bool {
    for s in &block.stmts {
        if stmt_diverges(s) {
            return true;
        }
    }
    if let Some(t) = &block.tail {
        expr_diverges(t)
    } else {
        false
    }
}
