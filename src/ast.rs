#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Int32,
    Int64,
    Float32,
    Float64,
    Bool,
    Str,
    Mem,
    RawPtr,
    Ptr(Box<Type>),
    Void,
    List(Box<Type>),
    Group(String),
}

impl Type {
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "int32" => Some(Self::Int32),
            "int64" => Some(Self::Int64),
            "float32" => Some(Self::Float32),
            "float64" => Some(Self::Float64),
            "bool" => Some(Self::Bool),
            "str" => Some(Self::Str),
            "ptr" => Some(Self::RawPtr),
            "void" => Some(Self::Void),
            _ => None,
        }
    }

    pub fn llvm_name(&self) -> String {
        match self {
            Self::Int32 => "i32".to_string(),
            Self::Int64 => "i64".to_string(),
            Self::Float32 => "float".to_string(),
            Self::Float64 => "double".to_string(),
            Self::Bool => "i1".to_string(),
            Self::Str | Self::Mem | Self::RawPtr | Self::Ptr(_) | Self::List(_) => "ptr".to_string(),
            Self::Void => "void".to_string(),
            Self::Group(name) => format!("%{name}"),
        }
    }

    pub fn display_name(&self) -> String {
        match self {
            Self::Int32 => "int32".to_string(),
            Self::Int64 => "int64".to_string(),
            Self::Float32 => "float32".to_string(),
            Self::Float64 => "float64".to_string(),
            Self::Bool => "bool".to_string(),
            Self::Str => "str".to_string(),
            Self::Mem => "mem".to_string(),
            Self::RawPtr => "ptr".to_string(),
            Self::Ptr(inner) => format!("ptr of {}", inner.display_name()),
            Self::Void => "void".to_string(),
            Self::List(inner) => format!("list<{}>", inner.display_name()),
            Self::Group(name) => name.clone(),
        }
    }

    pub fn byte_size(&self) -> i64 {
        match self {
            Self::Int32 | Self::Float32 => 4,
            Self::Int64 | Self::Float64 | Self::Str | Self::Mem | Self::RawPtr | Self::Ptr(_) | Self::List(_) | Self::Group(_) => 8,
            Self::Bool => 1,
            Self::Void => 0,
        }
    }

    pub fn is_int(&self) -> bool {
        matches!(self, Self::Int32 | Self::Int64)
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_int() || self.is_float()
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn error(line: usize, col: usize, message: impl Into<String>) -> Self {
        Self { line, col, message: message.into(), hint: None }
    }
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Text(String),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct NamedArg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
    Str(String),
    Interp(Vec<InterpPart>),
    List(Vec<Expr>),
    Index { target: Box<Expr>, index: Box<Expr> },
    Field { target: Box<Expr>, field: String },
    Method { target: Box<Expr>, name: String, args: Vec<Expr> },
    Ident(String),
    Unary { op: String, operand: Box<Expr> },
    Binary { op: String, left: Box<Expr>, right: Box<Expr> },
    Call { callee: String, args: Vec<NamedArg> },
    Ask(Box<Expr>),
    AddressOf(Box<Expr>),
    ValueAt(Box<Expr>),
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Type,
}

#[derive(Debug, Clone)]
pub struct GroupField {
    pub name: String,
    pub ty: Type,
}

#[derive(Debug, Clone)]
pub enum AssignTarget {
    Ident(String),
    Field { target: Expr, field: String },
    Index { target: Expr, index: Expr },
    ValueAt(Expr),
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Var { name: String, annotation: Option<Type>, value: Expr },
    Assign { target: AssignTarget, op: String, value: Expr },
    Say(Expr),
    Return(Option<Expr>),
    Fn { name: String, params: Vec<Param>, return_type: Type, body: Vec<Stmt> },
    Group { name: String, fields: Vec<GroupField> },
    Memory { size: Expr, name: String, body: Vec<Stmt> },
    Use(String),
    Link(String),
    External { name: String, params: Vec<Param>, return_type: Type },
    If { condition: Expr, then_body: Vec<Stmt>, elifs: Vec<(Expr, Vec<Stmt>)>, else_body: Vec<Stmt> },
    While { condition: Expr, body: Vec<Stmt> },
    For { variable: String, start: Expr, end: Expr, inclusive: bool, body: Vec<Stmt> },
    Repeat { variable: String, iterable: Expr, body: Vec<Stmt> },
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct Program {
    pub statements: Vec<Stmt>,
}
