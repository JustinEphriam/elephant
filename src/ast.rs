use crate::span::Span;

#[derive(Debug, Clone)]
pub struct ImportDef {
    pub alias: Option<String>,
    pub path: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ConstDef {
    pub is_pub: bool,
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TestDef {
    pub name: String,
    pub is_root: bool,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Module {
    pub imports: Vec<ImportDef>,
    pub consts: Vec<ConstDef>,
    pub types: Vec<TypeDef>,
    pub functions: Vec<FnDef>,
    pub tests: Vec<TestDef>,
}

#[derive(Debug, Clone)]
pub struct TypeDef {
    pub is_pub: bool,
    pub name: String,
    pub type_params: Vec<String>,
    pub variants: Vec<Variant>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<FieldDef>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FieldDef {
    pub name: Option<String>,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnDef {
    pub is_pub: bool,
    pub name: String,
    pub params: Vec<Param>,
    pub ret_type: Option<TypeExpr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParamMode {
    Owned,
    Ref,
    Mut,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub mode: ParamMode,
    pub ty: TypeExpr,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ArrayLen {
    Int(usize),
    Const {
        module: Option<String>,
        name: String,
        span: Span,
    },
}

#[derive(Debug, Clone)]
pub struct TypeExpr {
    pub module: Option<String>,
    pub name: String,
    pub args: Vec<TypeExpr>,
    pub array_len: Option<ArrayLen>,
    pub fn_sig: Option<(Vec<(ParamMode, TypeExpr)>, Box<TypeExpr>)>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ClosureParam {
    pub name: String,
    pub mode: Option<ParamMode>,
    pub ty: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum PlaceStep {
    Field(String),
    Index(Expr),
}

#[derive(Debug, Clone)]
pub struct AssignTarget {
    pub root: String,
    pub steps: Vec<PlaceStep>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ForIter {
    Range {
        start: Expr,
        end: Expr,
        inclusive: bool,
    },
    Collection(Expr),
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        name: String,
        mutable: bool,
        ty: Option<TypeExpr>,
        value: Expr,
        span: Span,
    },
    LetElse {
        pattern: Pattern,
        value: Expr,
        else_body: Block,
        span: Span,
    },
    LetPat {
        pattern: Pattern,
        value: Expr,
        span: Span,
    },
    Assign {
        target: AssignTarget,
        value: Expr,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    WhileLet {
        pattern: Pattern,
        scrutinee: Expr,
        body: Block,
        span: Span,
    },
    For {
        var: String,
        var_span: Span,
        iter: ForIter,
        body: Block,
        span: Span,
    },
    Defer {
        expr: Expr,
        span: Span,
    },
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntSuffix {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatSuffix {
    F32,
    F64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
    Concat,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(u64, Option<IntSuffix>),
    Float(f64, Option<FloatSuffix>),
    Bool(bool),
    Nil,
    String(String),
    StringInterp(Vec<InterpPart>),
    ArrayLit(Vec<Expr>),
    ArrayRepeat {
        value: Box<Expr>,
        len: ArrayLen,
    },
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
    },
    Var(String),
    Borrow {
        mutable: bool,
        inner: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Try(Box<Expr>),
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<CallArg>,
    },
    FieldAccess {
        target: Box<Expr>,
        field: String,
    },
    Constructor {
        module: Option<String>,
        name: String,
        args: Vec<ConstructorArg>,
    },
    Case {
        scrutinee: Box<Expr>,
        arms: Vec<CaseArm>,
    },
    If {
        cond: Box<Expr>,
        then_branch: Block,
        else_branch: Option<Box<Expr>>,
    },
    Block(Block),
    Spawn(Block),
    ThreadScope(Block),
    Closure {
        params: Vec<ClosureParam>,
        ret_type: Option<TypeExpr>,
        body: Block,
    },
    OwnedClosure {
        params: Vec<ClosureParam>,
        ret_type: Option<TypeExpr>,
        body: Block,
    },
    Break,
    Continue,
    Return(Option<Box<Expr>>),
}

#[derive(Debug, Clone)]
pub struct CallArg {
    pub label: Option<(String, Span)>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct ConstructorArg {
    pub label: Option<(String, Span)>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct PatternArg {
    pub label: Option<(String, Span)>,
    pub pattern: Pattern,
}

#[derive(Debug, Clone)]
pub struct CaseArm {
    pub pattern: Pattern,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum PatternKind {
    Wildcard,
    Var(String),
    Int(i128, Option<IntSuffix>),
    Bool(bool),
    Nil,
    Const {
        module: Option<String>,
        name: String,
    },
    Range {
        start: Box<Pattern>,
        end: Box<Pattern>,
        inclusive: bool,
    },
    Or(Vec<Pattern>),
    Constructor {
        module: Option<String>,
        name: String,
        args: Vec<PatternArg>,
        has_rest: bool,
    },
}
