#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

impl Span {
    pub fn new(file: impl Into<String>, line: usize, col: usize, len: usize) -> Self {
        Self {
            file: file.into(),
            line: line.max(1),
            col: col.max(1),
            len: len.max(1),
        }
    }

    pub fn synthetic() -> Self {
        Self {
            file: "<internal>".to_string(),
            line: 1,
            col: 1,
            len: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum InterpPartToken {
    Text(String),
    ExprSource { code: String, col_offset: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Structural
    Indent,
    Dedent,
    Newline,
    Eof,

    // Literals & identifiers
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    InterpStr(Vec<InterpPartToken>),

    // Keywords
    Say,
    Ask,
    To,
    Give,
    If,
    Else,
    Repeat,
    Times,
    From,
    In,
    While,
    Break,
    Continue,
    Group,
    Memory,
    Bytes,
    As,
    Use,
    Link,
    External,
    Ptr,
    Of,
    Address,
    Value,
    At,
    Null,
    Const,
    And,
    Or,
    Not,
    True,
    False,
    Sizeof,
    Needs,
    Can,
    Fail,
    Try,
    Move,
    Test,
    Fuzz,
    With,
    Expect,
    Parallel,
    Task,

    // Built-in type names
    TypeName(String),

    // Punctuation & operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    EqEq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    Arrow,
    Colon,
    Comma,
    Dot,
    LParen,
    RParen,
    LBracket,
    RBracket,
    AtSign,
}

impl TokenKind {
    pub fn describe(&self) -> String {
        match self {
            TokenKind::Indent => "indentation".to_string(),
            TokenKind::Dedent => "dedent".to_string(),
            TokenKind::Newline => "end of line".to_string(),
            TokenKind::Eof => "end of file".to_string(),
            TokenKind::Ident(s) => format!("'{s}'"),
            TokenKind::Int(n) => format!("'{n}'"),
            TokenKind::Float(f) => format!("'{f}'"),
            TokenKind::Str(s) => format!("\"{s}\""),
            TokenKind::InterpStr(_) => "interpolated string".to_string(),
            TokenKind::Say => "'say'".to_string(),
            TokenKind::Ask => "'ask'".to_string(),
            TokenKind::To => "'to'".to_string(),
            TokenKind::Give => "'give'".to_string(),
            TokenKind::If => "'if'".to_string(),
            TokenKind::Else => "'else'".to_string(),
            TokenKind::Repeat => "'repeat'".to_string(),
            TokenKind::Times => "'times'".to_string(),
            TokenKind::From => "'from'".to_string(),
            TokenKind::In => "'in'".to_string(),
            TokenKind::While => "'while'".to_string(),
            TokenKind::Break => "'break'".to_string(),
            TokenKind::Continue => "'continue'".to_string(),
            TokenKind::Group => "'group'".to_string(),
            TokenKind::Memory => "'memory'".to_string(),
            TokenKind::Bytes => "'bytes'".to_string(),
            TokenKind::As => "'as'".to_string(),
            TokenKind::Use => "'use'".to_string(),
            TokenKind::Link => "'link'".to_string(),
            TokenKind::External => "'external'".to_string(),
            TokenKind::Ptr => "'ptr'".to_string(),
            TokenKind::Of => "'of'".to_string(),
            TokenKind::Address => "'address'".to_string(),
            TokenKind::Value => "'value'".to_string(),
            TokenKind::At => "'at'".to_string(),
            TokenKind::Null => "'null'".to_string(),
            TokenKind::Const => "'const'".to_string(),
            TokenKind::And => "'and'".to_string(),
            TokenKind::Or => "'or'".to_string(),
            TokenKind::Not => "'not'".to_string(),
            TokenKind::True => "'true'".to_string(),
            TokenKind::False => "'false'".to_string(),
            TokenKind::Sizeof => "'sizeof'".to_string(),
            TokenKind::Needs => "'needs'".to_string(),
            TokenKind::Can => "'can'".to_string(),
            TokenKind::Fail => "'fail'".to_string(),
            TokenKind::Try => "'try'".to_string(),
            TokenKind::Move => "'move'".to_string(),
            TokenKind::Test => "'test'".to_string(),
            TokenKind::Fuzz => "'fuzz'".to_string(),
            TokenKind::With => "'with'".to_string(),
            TokenKind::Expect => "'expect'".to_string(),
            TokenKind::Parallel => "'parallel'".to_string(),
            TokenKind::Task => "'task'".to_string(),
            TokenKind::TypeName(s) => format!("type '{s}'"),
            TokenKind::Plus => "'+'".to_string(),
            TokenKind::Minus => "'-'".to_string(),
            TokenKind::Star => "'*'".to_string(),
            TokenKind::Slash => "'/'".to_string(),
            TokenKind::Percent => "'%'".to_string(),
            TokenKind::Eq => "'='".to_string(),
            TokenKind::PlusEq => "'+='".to_string(),
            TokenKind::MinusEq => "'-='".to_string(),
            TokenKind::StarEq => "'*='".to_string(),
            TokenKind::SlashEq => "'/='".to_string(),
            TokenKind::EqEq => "'=='".to_string(),
            TokenKind::Neq => "'!='".to_string(),
            TokenKind::Lt => "'<'".to_string(),
            TokenKind::Lte => "'<='".to_string(),
            TokenKind::Gt => "'>'".to_string(),
            TokenKind::Gte => "'>='".to_string(),
            TokenKind::Arrow => "'->'".to_string(),
            TokenKind::Colon => "':'".to_string(),
            TokenKind::Comma => "','".to_string(),
            TokenKind::Dot => "'.'".to_string(),
            TokenKind::LParen => "'('".to_string(),
            TokenKind::RParen => "')'".to_string(),
            TokenKind::LBracket => "'['".to_string(),
            TokenKind::RBracket => "']'".to_string(),
            TokenKind::AtSign => "'@'".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub lexeme: String,
    pub span: Span,
}
