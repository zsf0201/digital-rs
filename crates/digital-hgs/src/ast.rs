//! Abstract syntax tree for HGS.

use std::sync::Arc;

use crate::Value;

/// A reference chain: a variable name followed by `[index]`, `(args)` and
/// `.field` operations (mirrors Java's `ReferenceToVar` + chain of
/// `ReferenceToStruct` / `ReferenceToArray` / `ReferenceToFunc`).
#[derive(Clone, Debug)]
pub(crate) struct Ref {
    pub base: String,
    pub parts: Vec<RefPart>,
}

#[derive(Clone, Debug)]
pub(crate) enum RefPart {
    Index(Expr),
    Call(Vec<Expr>),
    Field(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinOp {
    Or,
    Xor,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    ShiftLeft,
    ShiftRight,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Int(i64),
    Double(f64),
    Str(String),
    Bool(bool),
    Ref(Ref),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    List(Vec<Expr>),
    Map(Vec<(String, Expr)>),
    Func(Arc<FuncDef>),
    /// Expression annotated with its source line (runtime error reporting).
    Line(u32, Box<Expr>),
}

/// A first-class function declaration: `func name(params) statement` or an
/// anonymous `func(params) statement` expression.
#[derive(Debug)]
pub(crate) struct FuncDef {
    pub params: Vec<String>,
    pub body: Stmt,
}

/// A closure: the function definition together with the scope chain captured
/// at the point where the `func` statement / literal was evaluated.
#[derive(Debug)]
pub(crate) struct Closure {
    pub func: Arc<FuncDef>,
    pub captured: Vec<Vec<(String, Value)>>,
    /// Name the function was declared with (bound inside the call frame so
    /// that recursion works).
    pub name: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum Stmt {
    Empty,
    /// `[export] ref := expr;`
    Decl {
        export: bool,
        r: Ref,
        expr: Expr,
    },
    /// `ref = expr;`
    Assign {
        r: Ref,
        expr: Expr,
    },
    /// `ref++;`
    Inc(Ref),
    /// `ref--;`
    Dec(Ref),
    /// `ref;`
    ExprRef(Ref),
    /// `{ ... }` — does *not* create a new scope.
    Block(Vec<Stmt>),
    If {
        cond: Expr,
        then: Box<Stmt>,
        els: Option<Box<Stmt>>,
    },
    For {
        init: Box<Stmt>,
        cond: Expr,
        inc: Box<Stmt>,
        body: Box<Stmt>,
    },
    While {
        cond: Expr,
        body: Box<Stmt>,
    },
    Repeat {
        body: Box<Stmt>,
        cond: Expr,
    },
    /// `func name(params) body`
    FuncDecl {
        name: String,
        func: Arc<FuncDef>,
    },
    /// `return expr;`
    Return(Expr),
    /// Literal template text emitted to the output buffer.
    PrintText(String),
    /// `<?= expr ?>` — evaluates and prints the value.
    PrintExpr(Expr),
    /// Statement annotated with its source line (runtime error reporting).
    Line(u32, Box<Stmt>),
}
