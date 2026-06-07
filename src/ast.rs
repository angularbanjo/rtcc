use crate::diagnostics::Span;

#[derive(Debug, Clone)]
pub struct Program {
    pub decls: Vec<Decl>,
}

#[derive(Debug, Clone)]
pub struct Decl {
    pub kind: DeclKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum DeclKind {
    Const {
        name: String,
        ty: Type,
        value: Expr,
        is_private: bool,
    },
    Var {
        name: String,
        ty: Type,
        value: Expr,
        is_private: bool,
        attrs: Vec<Attr>,
    },
    Fn {
        name: String,
        attrs: Vec<FnAttr>,
        params: Vec<Param>,
        receiver: Option<Receiver>,
        ret: Option<Type>,
        body: Block,
        is_private: bool,
    },
    BareCall(Expr),
    Import(String),
    Raw(String),
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

/// A function's context receiver, e.g. the `dl: Download` in
/// `fn move_completed(dl: Download)`. Entering a context always means binding a
/// receiver you call methods on (`dl.name()`), mirroring multicall closures.
#[derive(Debug, Clone)]
pub struct Receiver {
    pub name: String,
    pub ctx: ContextType,
    pub span: Span,
}

/// A Rust-style attribute on a function, e.g. `#[schedule(delay = 10, ...)]` or
/// `#[on(event.download.finished)]`. The attribute wires the function up as a
/// schedule or event handler; the function itself is always a normal callable.
#[derive(Debug, Clone)]
pub struct FnAttr {
    pub kind: FnAttrKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum FnAttrKind {
    /// `#[schedule(name?, delay = N, interval = N)]`. `name` overrides the
    /// rtorrent schedule key, which otherwise derives from the function name.
    Schedule {
        name: Option<String>,
        delay: u64,
        interval: u64,
    },
    /// `#[on(event.path, key = "...")]`. `key` overrides the rtorrent method key,
    /// which otherwise derives from the function name.
    On {
        event: String,
        key: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Value,
    Bool,
    String,
    List,
    Void,
    Tuple(Vec<Type>),
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Type::Value => write!(f, "value"),
            Type::Bool => write!(f, "bool"),
            Type::String => write!(f, "string"),
            Type::List => write!(f, "list"),
            Type::Void => write!(f, "void"),
            Type::Tuple(ts) => {
                write!(f, "(")?;
                for (i, t) in ts.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{t}")?;
                }
                write!(f, ")")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextType {
    Download,
    File,
    Peer,
    Tracker,
}

impl std::fmt::Display for ContextType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ContextType::Download => write!(f, "Download"),
            ContextType::File => write!(f, "File"),
            ContextType::Peer => write!(f, "Peer"),
            ContextType::Tracker => write!(f, "Tracker"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attr {
    Static,
    Rlookup,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub expr: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Expr(Expr),
    Let {
        name: String,
        ty: Type,
        value: Expr,
    },
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    IntLit(i64),
    StringLit(String),
    BoolLit(bool),
    Ident(String),
    Call {
        name: String,
        args: Vec<Expr>,
    },
    If {
        cond: Box<Expr>,
        then_block: Block,
        else_block: Option<Block>,
    },
    BinOp {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    UnaryOp {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Tuple(Vec<Expr>),
    Block(Block),
    Multicall {
        source: MulticallSource,
        filter: Option<Box<Expr>>,
        param_name: String,
        param_type: ContextType,
        ret_ty: Option<Type>,
        body: Block,
    },
}

/// What a multicall iterates over. The source determines both the rtorrent
/// multicall command and its target argument, so the written form is never
/// decorative.
#[derive(Debug, Clone)]
pub enum MulticallSource {
    /// `view(V)` — iterates downloads in a named view. Yields `Download`;
    /// the multicall target is the view name expression `V`.
    View(Box<Expr>),
    /// `<download>.files()/.peers()/.trackers()` — iterates the children of the
    /// current download. Yields `kind`; the multicall target is that download's
    /// hash (`$d.hash=`). `download_recv` is the receiver name (e.g. `"dl"`),
    /// retained for context/scope validation in typeck.
    Children {
        kind: ContextType,
        download_recv: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
}

impl std::fmt::Display for BinOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BinOp::Add => write!(f, "+"),
            BinOp::Sub => write!(f, "-"),
            BinOp::Mul => write!(f, "*"),
            BinOp::Div => write!(f, "/"),
            BinOp::Mod => write!(f, "%"),
            BinOp::Eq => write!(f, "=="),
            BinOp::Ne => write!(f, "!="),
            BinOp::Lt => write!(f, "<"),
            BinOp::Gt => write!(f, ">"),
            BinOp::Le => write!(f, "<="),
            BinOp::Ge => write!(f, ">="),
            BinOp::And => write!(f, "&&"),
            BinOp::Or => write!(f, "||"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}
