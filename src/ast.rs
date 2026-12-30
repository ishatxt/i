use crate::token::Span;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Int8,
    Int16,
    Int32,
    Int64,
    UInt8,
    UInt32,
    UInt64,
    Float32,
    Float64,
    Bool,
    Str,
    Void,
    RawPtr,
    Ptr(Box<Type>),
    List(Box<Type>),
    Group(String),
    Mem,
}

impl Type {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "int8" => Some(Self::Int8),
            "int16" => Some(Self::Int16),
            "int32" => Some(Self::Int32),
            "int64" => Some(Self::Int64),
            "uint8" => Some(Self::UInt8),
            "uint32" => Some(Self::UInt32),
            "uint64" => Some(Self::UInt64),
            "float32" => Some(Self::Float32),
            "float64" => Some(Self::Float64),
            "bool" => Some(Self::Bool),
            "str" => Some(Self::Str),
            "void" => Some(Self::Void),
            "ptr" => Some(Self::RawPtr),
            _ => None,
        }
    }

    pub fn llvm_name(&self) -> String {
        match self {
            Self::Int8 | Self::UInt8 => "i8".to_string(),
            Self::Int16 => "i16".to_string(),
            Self::Int32 | Self::UInt32 => "i32".to_string(),
            Self::Int64 | Self::UInt64 => "i64".to_string(),
            Self::Float32 => "float".to_string(),
            Self::Float64 => "double".to_string(),
            Self::Bool => "i1".to_string(),
            Self::Void => "void".to_string(),
            Self::Str | Self::RawPtr | Self::Ptr(_) | Self::Mem => "ptr".to_string(),
            Self::List(_) => "%struct.IList".to_string(),
            Self::Group(name) => format!("%struct.{name}"),
        }
    }

    pub fn display_name(&self) -> String {
        match self {
            Self::Int8 => "int8".to_string(),
            Self::Int16 => "int16".to_string(),
            Self::Int32 => "int32".to_string(),
            Self::Int64 => "int64".to_string(),
            Self::UInt8 => "uint8".to_string(),
            Self::UInt32 => "uint32".to_string(),
            Self::UInt64 => "uint64".to_string(),
            Self::Float32 => "float32".to_string(),
            Self::Float64 => "float64".to_string(),
            Self::Bool => "bool".to_string(),
            Self::Str => "str".to_string(),
            Self::Void => "void".to_string(),
            Self::RawPtr => "ptr".to_string(),
            Self::Ptr(inner) => format!("ptr of {}", inner.display_name()),
            Self::List(inner) => format!("list of {}", inner.display_name()),
            Self::Group(name) => name.clone(),
            Self::Mem => "memory".to_string(),
        }
    }

    pub fn is_signed_int(&self) -> bool {
        matches!(self, Self::Int8 | Self::Int16 | Self::Int32 | Self::Int64)
    }

    pub fn is_unsigned_int(&self) -> bool {
        matches!(self, Self::UInt8 | Self::UInt32 | Self::UInt64)
    }

    pub fn is_int(&self) -> bool {
        self.is_signed_int() || self.is_unsigned_int()
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_int() || self.is_float()
    }

    pub fn is_pointer_like(&self) -> bool {
        matches!(self, Self::RawPtr | Self::Ptr(_) | Self::Mem | Self::Str)
    }

    pub fn bit_width(&self) -> u32 {
        match self {
            Self::Bool => 1,
            Self::Int8 | Self::UInt8 => 8,
            Self::Int16 => 16,
            Self::Int32 | Self::UInt32 | Self::Float32 => 32,
            Self::Int64 | Self::UInt64 | Self::Float64 => 64,
            Self::Void => 0,
            _ => 64,
        }
    }

    pub fn byte_size(&self, groups: &std::collections::HashMap<String, Vec<GroupField>>) -> i64 {
        match self {
            Self::Void => 0,
            Self::Bool | Self::Int8 | Self::UInt8 => 1,
            Self::Int16 => 2,
            Self::Int32 | Self::UInt32 | Self::Float32 => 4,
            Self::Int64 | Self::UInt64 | Self::Float64 | Self::Str | Self::RawPtr | Self::Ptr(_) | Self::Mem => 8,
            Self::List(_) => 24,
            Self::Group(name) => {
                if let Some(fields) = groups.get(name) {
                    let mut size = 0i64;
                    let mut max_align = 1i64;
                    for f in fields {
                        let fs = f.ty.byte_size(groups);
                        let align = f.ty.align(groups);
                        if align > max_align {
                            max_align = align;
                        }
                        if size % align != 0 {
                            size += align - (size % align);
                        }
                        size += fs;
                    }
                    if max_align > 1 && size % max_align != 0 {
                        size += max_align - (size % max_align);
                    }
                    size
                } else {
                    8
                }
            }
        }
    }

    pub fn align(&self, groups: &std::collections::HashMap<String, Vec<GroupField>>) -> i64 {
        match self {
            Self::Void | Self::Bool | Self::Int8 | Self::UInt8 => 1,
            Self::Int16 => 2,
            Self::Int32 | Self::UInt32 | Self::Float32 => 4,
            Self::Int64 | Self::UInt64 | Self::Float64 | Self::Str | Self::RawPtr | Self::Ptr(_) | Self::Mem | Self::List(_) => 8,
            Self::Group(name) => groups
                .get(name)
                .map(|fields| fields.iter().map(|f| f.ty.align(groups)).max().unwrap_or(1))
                .unwrap_or(8),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Effect {
    Io,
    Files,
    Memory,
    Ffi,
}

impl Effect {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "io" => Some(Self::Io),
            "files" => Some(Self::Files),
            "memory" => Some(Self::Memory),
            "ffi" => Some(Self::Ffi),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::Files => "files",
            Self::Memory => "memory",
            Self::Ffi => "ffi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeriveTrait {
    Eq,
    Show,
    Json,
}

impl DeriveTrait {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "eq" => Some(Self::Eq),
            "show" => Some(Self::Show),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Show => "show",
            Self::Json => "json",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MockKind {
    Files,
    Io,
}

impl MockKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "files" => Some(Self::Files),
            "io" => Some(Self::Io),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Io => "io",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaskStmt {
    pub name: String,
    pub call: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ChoiceVariant {
    pub name: String,
    pub fields: Vec<GroupField>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum MatchPattern {
    Variant {
        name: String,
        bindings: Vec<String>,
    },
    Wildcard,
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: MatchPattern,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FuzzParam {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct GroupField {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct NamedArg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Text(String),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    And,
    Or,
}

impl BinaryOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::Eq => "==",
            Self::Neq => "!=",
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::And => "and",
            Self::Or => "or",
        }
    }
}

#[derive(Debug, Clone)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
    Str(String),
    Interp(Vec<InterpPart>),
    Ident(String),
    List(Vec<Expr>),
    Unary { op: UnaryOp, operand: Box<Expr> },
    Binary { op: BinaryOp, left: Box<Expr>, right: Box<Expr> },
    Cast { expr: Box<Expr>, target: Type },
    Sizeof(Type),
    AddressOf(Box<Expr>),
    ValueAt(Box<Expr>),
    Ask(Box<Expr>),
    Try(Box<Expr>),
    Move(String),
    Call { callee: String, args: Vec<NamedArg> },
    ChoiceInit { choice_name: String, variant: String, args: Vec<NamedArg> },
    Index { target: Box<Expr>, index: Box<Expr> },
    Field { target: Box<Expr>, field: String },
    Method { target: Box<Expr>, name: String, args: Vec<Expr> },
}

#[derive(Debug, Clone)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
}

impl AssignOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Assign => "=",
            Self::AddAssign => "+=",
            Self::SubAssign => "-=",
            Self::MulAssign => "*=",
            Self::DivAssign => "/=",
        }
    }
}

#[derive(Debug, Clone)]
pub enum AssignTarget {
    Ident(String),
    Field { target: Expr, field: String },
    Index { target: Expr, index: Expr },
    ValueAt(Expr),
}

#[derive(Debug, Clone)]
pub enum RepeatKind {
    Times { count: Expr },
    Range { var: String, start: Expr, end: Expr },
    In { var: String, iterable: Expr },
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Let {
        name: String,
        is_const: bool,
        annotation: Option<Type>,
        value: Expr,
    },
    Assign {
        target: AssignTarget,
        op: AssignOp,
        value: Expr,
    },
    Say(Expr),
    Give(Option<Expr>),
    Fail(Expr),
    Expect(Expr),
    If {
        condition: Expr,
        then_body: Vec<Stmt>,
        else_ifs: Vec<(Expr, Vec<Stmt>)>,
        else_body: Vec<Stmt>,
    },
    Repeat {
        kind: RepeatKind,
        body: Vec<Stmt>,
    },
    While {
        condition: Expr,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    Fn {
        name: String,
        params: Vec<Param>,
        return_type: Type,
        effects: Vec<Effect>,
        can_fail: bool,
        body: Vec<Stmt>,
    },
    Test {
        name: String,
        body: Vec<Stmt>,
    },
    Fuzz {
        name: String,
        params: Vec<FuzzParam>,
        body: Vec<Stmt>,
    },
    Group {
        name: String,
        derives: Vec<DeriveTrait>,
        fields: Vec<GroupField>,
    },
    Choice {
        name: String,
        variants: Vec<ChoiceVariant>,
    },
    Match {
        scrutinee: Expr,
        arms: Vec<MatchArm>,
    },
    Require(Expr),
    Ensure(Expr),
    WithMock {
        kind: MockKind,
        body: Vec<Stmt>,
    },
    Parallel {
        tasks: Vec<TaskStmt>,
    },
    Memory {
        size: Expr,
        name: String,
        body: Vec<Stmt>,
    },
    Use(String),
    Link(String),
    External {
        name: String,
        params: Vec<Param>,
        return_type: Type,
    },
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct Program {
    pub statements: Vec<Stmt>,
}
