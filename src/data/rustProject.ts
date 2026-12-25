export interface ProjectFile {
  path: string;
  language: 'rust' | 'toml' | 'markdown' | 'i' | 'yaml';
  description: string;
  content: string;
}

export const RUST_PROJECT_FILES: ProjectFile[] = [
  {
    path: 'Cargo.toml',
    language: 'toml',
    description: 'Cargo manifest for the standalone i-lang v0.2 compiler (binary name: i)',
    content: `[package]
name = "i-lang"
version = "0.2.0"
edition = "2021"
description = "Standalone compiler for the I programming language (.i) emitting modern LLVM IR"

[[bin]]
name = "i"
path = "src/main.rs"

[dependencies]
# Zero external dependencies: pure Rust frontend + direct LLVM IR (.ll) text emission
`,
  },
  {
    path: '.github/workflows/test.yml',
    language: 'yaml',
    description: 'GitHub Actions workflow testing hello.i, speed.i, and milestone2.i on every push',
    content: `name: Test I Language Compiler

on:
  push:
    branches: ["**"]
  pull_request:
    branches: ["**"]

jobs:
  build-and-test:
    runs-on: ubuntu-latest
    steps:
      - name: Checkout repository
        uses: actions/checkout@v4

      - name: Install stable Rust toolchain
        uses: dtolnay/rust-toolchain@stable

      - name: Install clang
        run: |
          sudo apt-get update
          sudo apt-get install -y clang

      - name: Build i compiler (release)
        run: cargo build --release

      - name: Compile and run examples/hello.i
        run: |
          ./target/release/i build examples/hello.i -o build_hello
          ./build_hello

      - name: Compile and run examples/speed.i
        run: |
          ./target/release/i build examples/speed.i -o build_speed
          ./build_speed

      - name: Compile and run examples/milestone2.i
        run: |
          ./target/release/i build examples/milestone2.i -o build_milestone2
          ./build_milestone2
`,
  },
  {
    path: 'README.md',
    language: 'markdown',
    description: 'Build, Milestone 2 feature overview, and CLI usage instructions',
    content: `# i-lang (v0.2 — Milestone 2)

Standalone compiler for **I** (\`.i\`), written in zero-dependency Rust.
Emits clean, modern **LLVM IR (\`.ll\`)** using opaque pointers (\`ptr\`) and invokes \`clang -O3\` to produce native executables.

## Build & Run

\`\`\`bash
cargo build --release
./target/release/i build examples/hello.i -o hello && ./hello
./target/release/i build examples/speed.i -o speed && ./speed
./target/release/i build examples/milestone2.i -o milestone2 && ./milestone2
\`\`\`

## Milestone 2 Features

- Dynamic lists (\`nums = [10, 20, 30]\`, \`.add(val)\`, \`nums[0]\`, \`.len\`, \`repeat item in nums:\`)
- Custom data groups (\`group Player:\`, named constructors, \`hero.hp -= 10\`)
- Scoped low-level memory blocks (\`memory 1024 bytes as box:\` with automatic \`@free\`)
- GitHub Actions workflow (\`.github/workflows/test.yml\`) compiling and running all examples with \`clang -O3\`
`,
  },
  {
    path: 'src/main.rs',
    language: 'rust',
    description: 'CLI entry point supporting build, emit-ir, and check subcommands',
    content: `mod ast;
mod codegen;
mod driver;
mod lexer;
mod parser;
mod typecheck;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

fn print_usage() {
    eprintln!("I Language Compiler v0.2");
    eprintln!();
    eprintln!("Usage:");
    eprintln!("  i build <file.i> [-o <output>]    Emit LLVM IR (.ll) and compile with clang -O3");
    eprintln!("  i emit-ir <file.i> [-o <file.ll>] Emit modern LLVM IR (.ll) only");
    eprintln!("  i check <file.i>                  Run lexer, parser, and type checker");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        print_usage();
        process::exit(1);
    }

    let cmd = args[1].as_str();
    let input_path = PathBuf::from(&args[2]);
    let mut output_override: Option<PathBuf> = None;

    let mut i = 3;
    while i < args.len() {
        if args[i] == "-o" && i + 1 < args.len() {
            output_override = Some(PathBuf::from(&args[i + 1]));
            i += 2;
        } else {
            eprintln!("error: unrecognized option '{}'", args[i]);
            print_usage();
            process::exit(1);
        }
    }

    let source = match fs::read_to_string(&input_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("error: cannot read '{}': {}", input_path.display(), err);
            process::exit(1);
        }
    };

    let tokens = match lexer::tokenize(&source) {
        Ok(t) => t,
        Err(diags) => {
            driver::report_diagnostics(&input_path, &source, &diags);
            process::exit(1);
        }
    };

    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(diags) => {
            driver::report_diagnostics(&input_path, &source, &diags);
            process::exit(1);
        }
    };

    if let Err(diags) = typecheck::check(&program) {
        driver::report_diagnostics(&input_path, &source, &diags);
        process::exit(1);
    }

    if cmd == "check" {
        println!("ok: {} passed syntax and type checks", input_path.display());
        return;
    }

    let llvm_ir = codegen::emit_llvm_ir(&program);
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");

    match cmd {
        "emit-ir" => {
            let ll_path = output_override.unwrap_or_else(|| PathBuf::from(format!("{stem}.ll")));
            if let Err(err) = fs::write(&ll_path, &llvm_ir) {
                eprintln!("error: failed to write '{}': {}", ll_path.display(), err);
                process::exit(1);
            }
            println!("wrote {}", ll_path.display());
        }
        "build" => {
            let ll_path = PathBuf::from(format!("{stem}.ll"));
            let bin_path = output_override.unwrap_or_else(|| PathBuf::from(stem));
            if let Err(err) = fs::write(&ll_path, &llvm_ir) {
                eprintln!("error: failed to write '{}': {}", ll_path.display(), err);
                process::exit(1);
            }
            if let Err(msg) = driver::invoke_clang(&ll_path, &bin_path) {
                eprintln!("error: {msg}");
                process::exit(1);
            }
            println!("built {} (via clang -O3 from {})", bin_path.display(), ll_path.display());
        }
        _ => {
            eprintln!("error: unknown command '{cmd}'");
            print_usage();
            process::exit(1);
        }
    }
}
`,
  },
  {
    path: 'src/ast.rs',
    language: 'rust',
    description: 'Type system, AST nodes, and diagnostics including List, Group, Memory, Repeat, and AssignTarget',
    content: `#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Int32,
    Int64,
    Float32,
    Float64,
    Bool,
    Str,
    Mem,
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
            Self::Str | Self::Mem | Self::List(_) => "ptr".to_string(),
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
            Self::Void => "void".to_string(),
            Self::List(inner) => format!("list<{}>", inner.display_name()),
            Self::Group(name) => name.clone(),
        }
    }

    pub fn byte_size(&self) -> i64 {
        match self {
            Self::Int32 | Self::Float32 => 4,
            Self::Int64 | Self::Float64 | Self::Str | Self::Mem | Self::List(_) | Self::Group(_) => 8,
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
`,
  },
  {
    path: 'src/lexer.rs',
    language: 'rust',
    description: 'Indentation-aware lexer extended for Milestone 2 keywords, brackets, dot, and compound assignments',
    content: `use crate::ast::Diagnostic;

#[derive(Debug, Clone, PartialEq)]
pub enum InterpSegment {
    Text(String),
    Expr(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Int,
    Float,
    Str,
    InterpStr(Vec<InterpSegment>),
    Bool,
    Ident,
    Type,
    Say,
    Define,
    Return,
    If,
    Elif,
    Else,
    While,
    For,
    Repeat,
    In,
    Group,
    Memory,
    Bytes,
    As,
    And,
    Or,
    Not,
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
    Colon,
    Comma,
    Dot,
    Arrow,
    DotDot,
    DotDotEq,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub lexeme: String,
    pub line: usize,
    pub col: usize,
}

fn keyword(word: &str) -> Option<TokenKind> {
    match word {
        "say" => Some(TokenKind::Say),
        "define" | "fn" => Some(TokenKind::Define),
        "return" | "give" => Some(TokenKind::Return),
        "if" => Some(TokenKind::If),
        "elif" => Some(TokenKind::Elif),
        "else" => Some(TokenKind::Else),
        "while" => Some(TokenKind::While),
        "for" => Some(TokenKind::For),
        "repeat" => Some(TokenKind::Repeat),
        "in" => Some(TokenKind::In),
        "group" => Some(TokenKind::Group),
        "memory" => Some(TokenKind::Memory),
        "bytes" => Some(TokenKind::Bytes),
        "as" => Some(TokenKind::As),
        "and" => Some(TokenKind::And),
        "or" => Some(TokenKind::Or),
        "not" => Some(TokenKind::Not),
        "true" | "false" => Some(TokenKind::Bool),
        "int32" | "int64" | "float32" | "float64" | "bool" | "str" | "void" => Some(TokenKind::Type),
        _ => None,
    }
}

fn split_interpolation(raw: &str) -> Result<(bool, Vec<InterpSegment>), String> {
    let mut parts = Vec::new();
    let mut buf = String::new();
    let mut has_interp = false;
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '\\\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => buf.push('\\n'),
                't' => buf.push('\\t'),
                '"' => buf.push('"'),
                '\\\\' => buf.push('\\\\'),
                '{' => buf.push('{'),
                '}' => buf.push('}'),
                other => buf.push(other),
            }
            i += 2;
            continue;
        }
        if chars[i] == '{' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '}' {
                j += 1;
            }
            if j >= chars.len() {
                return Err("unclosed '{' inside interpolated string".into());
            }
            let expr_text: String = chars[i + 1..j].iter().collect();
            let trimmed = expr_text.trim();
            if !trimmed.is_empty() {
                if !buf.is_empty() {
                    parts.push(InterpSegment::Text(std::mem::take(&mut buf)));
                }
                parts.push(InterpSegment::Expr(trimmed.to_string()));
                has_interp = true;
                i = j + 1;
                continue;
            }
        }
        buf.push(chars[i]);
        i += 1;
    }

    if !buf.is_empty() {
        parts.push(InterpSegment::Text(buf));
    }
    Ok((has_interp, parts))
}

pub fn tokenize(source: &str) -> Result<Vec<Token>, Vec<Diagnostic>> {
    let mut tokens = Vec::new();
    let mut diags = Vec::new();
    let mut indent_stack: Vec<usize> = vec![0];
    let mut delim_depth: usize = 0;

    let lines: Vec<&str> = source.lines().collect();

    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let bytes = line.as_bytes();
        let mut start = 0;
        let mut indent = 0;

        while start < bytes.len() && (bytes[start] == b' ' || bytes[start] == b'\\t') {
            indent += if bytes[start] == b'\\t' { 4 } else { 1 };
            start += 1;
        }

        if start >= bytes.len() || bytes[start] == b'#' {
            continue;
        }

        if delim_depth == 0 {
            let top = *indent_stack.last().unwrap_or(&0);
            if indent > top {
                indent_stack.push(indent);
                tokens.push(Token { kind: TokenKind::Indent, lexeme: String::new(), line: line_no, col: 1 });
            } else if indent < top {
                while indent_stack.len() > 1 && indent < *indent_stack.last().unwrap() {
                    indent_stack.pop();
                    tokens.push(Token { kind: TokenKind::Dedent, lexeme: String::new(), line: line_no, col: 1 });
                }
                if indent != *indent_stack.last().unwrap() {
                    diags.push(Diagnostic::error(
                        line_no,
                        1,
                        format!("inconsistent indentation ({indent} spaces)"),
                    ));
                }
            }
        }

        let chars: Vec<char> = line.chars().collect();
        let mut i = start;
        while i < chars.len() {
            let ch = chars[i];
            let col = i + 1;

            if ch == ' ' || ch == '\\t' {
                i += 1;
                continue;
            }
            if ch == '#' {
                break;
            }
            if ch.is_ascii_digit() {
                let mut end = i;
                while end < chars.len() && chars[end].is_ascii_digit() {
                    end += 1;
                }
                let mut is_float = false;
                if end + 1 < chars.len() && chars[end] == '.' && chars[end + 1].is_ascii_digit() {
                    is_float = true;
                    end += 1;
                    while end < chars.len() && chars[end].is_ascii_digit() {
                        end += 1;
                    }
                }
                let lexeme: String = chars[i..end].iter().collect();
                tokens.push(Token {
                    kind: if is_float { TokenKind::Float } else { TokenKind::Int },
                    lexeme,
                    line: line_no,
                    col,
                });
                i = end;
                continue;
            }
            if ch == '"' {
                let mut end = i + 1;
                let mut closed = false;
                while end < chars.len() {
                    if chars[end] == '\\\\' && end + 1 < chars.len() {
                        end += 2;
                        continue;
                    }
                    if chars[end] == '"' {
                        closed = true;
                        break;
                    }
                    end += 1;
                }
                if !closed {
                    diags.push(Diagnostic::error(line_no, col, "unterminated string literal"));
                    break;
                }
                let inner: String = chars[i + 1..end].iter().collect();
                match split_interpolation(&inner) {
                    Ok((true, parts)) => tokens.push(Token {
                        kind: TokenKind::InterpStr(parts),
                        lexeme: inner,
                        line: line_no,
                        col,
                    }),
                    Ok((false, parts)) => {
                        let text = parts
                            .into_iter()
                            .filter_map(|p| match p {
                                InterpSegment::Text(t) => Some(t),
                                InterpSegment::Expr(_) => None,
                            })
                            .collect::<String>();
                        tokens.push(Token { kind: TokenKind::Str, lexeme: text, line: line_no, col });
                    }
                    Err(msg) => diags.push(Diagnostic::error(line_no, col, msg)),
                }
                i = end + 1;
                continue;
            }
            if ch.is_ascii_alphabetic() || ch == '_' {
                let mut end = i;
                while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                let word: String = chars[i..end].iter().collect();
                let kind = keyword(&word).unwrap_or(TokenKind::Ident);
                tokens.push(Token { kind, lexeme: word, line: line_no, col });
                i = end;
                continue;
            }

            let rest: String = chars[i..].iter().take(3).collect();
            if rest == "..=" {
                tokens.push(Token { kind: TokenKind::DotDotEq, lexeme: "..=".into(), line: line_no, col });
                i += 3;
                continue;
            }
            let two: String = chars[i..].iter().take(2).collect();
            let two_kind = match two.as_str() {
                ".." => Some(TokenKind::DotDot),
                "->" => Some(TokenKind::Arrow),
                "==" => Some(TokenKind::EqEq),
                "!=" => Some(TokenKind::Neq),
                "<=" => Some(TokenKind::Lte),
                ">=" => Some(TokenKind::Gte),
                "+=" => Some(TokenKind::PlusEq),
                "-=" => Some(TokenKind::MinusEq),
                "*=" => Some(TokenKind::StarEq),
                "/=" => Some(TokenKind::SlashEq),
                _ => None,
            };
            if let Some(kind) = two_kind {
                tokens.push(Token { kind, lexeme: two, line: line_no, col });
                i += 2;
                continue;
            }

            let single = match ch {
                '+' => Some(TokenKind::Plus),
                '-' => Some(TokenKind::Minus),
                '*' => Some(TokenKind::Star),
                '/' => Some(TokenKind::Slash),
                '%' => Some(TokenKind::Percent),
                '=' => Some(TokenKind::Eq),
                '<' => Some(TokenKind::Lt),
                '>' => Some(TokenKind::Gt),
                ':' => Some(TokenKind::Colon),
                ',' => Some(TokenKind::Comma),
                '.' => Some(TokenKind::Dot),
                '(' => { delim_depth += 1; Some(TokenKind::LParen) }
                ')' => { delim_depth = delim_depth.saturating_sub(1); Some(TokenKind::RParen) }
                '[' => { delim_depth += 1; Some(TokenKind::LBracket) }
                ']' => { delim_depth = delim_depth.saturating_sub(1); Some(TokenKind::RBracket) }
                _ => None,
            };

            match single {
                Some(kind) => tokens.push(Token { kind, lexeme: ch.to_string(), line: line_no, col }),
                None => diags.push(Diagnostic::error(line_no, col, format!("unexpected character '{ch}'"))),
            }
            i += 1;
        }

        if delim_depth == 0 {
            tokens.push(Token { kind: TokenKind::Newline, lexeme: "\\n".into(), line: line_no, col: line.len() + 1 });
        }
    }

    while indent_stack.len() > 1 {
        indent_stack.pop();
        tokens.push(Token { kind: TokenKind::Dedent, lexeme: String::new(), line: lines.len().max(1), col: 1 });
    }
    tokens.push(Token { kind: TokenKind::Eof, lexeme: String::new(), line: lines.len().max(1), col: 1 });

    if diags.is_empty() { Ok(tokens) } else { Err(diags) }
}
`,
  },
  {
    path: 'src/parser.rs',
    language: 'rust',
    description: 'Recursive-descent parser supporting lists, groups, named constructors, memory blocks, repeat loops, and compound assigns',
    content: `use crate::ast::{AssignTarget, Diagnostic, Expr, ExprKind, GroupField, InterpPart, NamedArg, Param, Program, Stmt, StmtKind, Type};
use crate::lexer::{self, InterpSegment, Token, TokenKind};

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    diags: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0, diags: Vec::new() }
    }

    fn peek(&self, offset: usize) -> &Token {
        self.tokens.get(self.pos + offset).unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek(0).kind, TokenKind::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek(0).clone();
        if !self.is_eof() { self.pos += 1; }
        tok
    }

    fn match_kind(&mut self, kind: &TokenKind) -> bool {
        if &self.peek(0).kind == kind { self.pos += 1; true } else { false }
    }

    fn expect(&mut self, kind: TokenKind, message: &str) -> Option<Token> {
        if std::mem::discriminant(&self.peek(0).kind) == std::mem::discriminant(&kind) {
            Some(self.advance())
        } else {
            let t = self.peek(0).clone();
            self.diags.push(Diagnostic::error(t.line, t.col, format!("{message} (got '{}')", t.lexeme)));
            None
        }
    }

    fn skip_newlines(&mut self) {
        while self.match_kind(&TokenKind::Newline) {}
    }

    fn parse_type(&mut self) -> Option<Type> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Type => {
                self.advance();
                Type::from_name(&tok.lexeme)
            }
            TokenKind::Ident => {
                self.advance();
                Some(Type::Group(tok.lexeme))
            }
            _ => {
                self.diags.push(Diagnostic::error(tok.line, tok.col, format!("expected type name (got '{}')", tok.lexeme)));
                None
            }
        }
    }

    fn parse_program(&mut self) -> Program {
        let mut statements = Vec::new();
        self.skip_newlines();
        while !self.is_eof() {
            if let Some(stmt) = self.parse_stmt() {
                statements.push(stmt);
            } else {
                while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Newline | TokenKind::Dedent) {
                    self.advance();
                }
                self.match_kind(&TokenKind::Newline);
            }
            self.skip_newlines();
        }
        Program { statements }
    }

    fn parse_block(&mut self) -> Vec<Stmt> {
        self.expect(TokenKind::Newline, "expected newline before indented block");
        self.skip_newlines();
        if !self.match_kind(&TokenKind::Indent) {
            let t = self.peek(0);
            self.diags.push(Diagnostic::error(t.line, t.col, "expected an indented block"));
            return Vec::new();
        }
        let mut body = Vec::new();
        self.skip_newlines();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Dedent) {
            if let Some(s) = self.parse_stmt() { body.push(s); }
            self.skip_newlines();
        }
        self.match_kind(&TokenKind::Dedent);
        body
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Say => {
                self.advance();
                let expr = self.parse_expr()?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt { kind: StmtKind::Say(expr), line: tok.line, col: tok.col })
            }
            TokenKind::Return => {
                self.advance();
                if matches!(self.peek(0).kind, TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof) {
                    self.match_kind(&TokenKind::Newline);
                    return Some(Stmt { kind: StmtKind::Return(None), line: tok.line, col: tok.col });
                }
                let expr = self.parse_expr()?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt { kind: StmtKind::Return(Some(expr)), line: tok.line, col: tok.col })
            }
            TokenKind::Define => self.parse_fn(),
            TokenKind::Group => self.parse_group(),
            TokenKind::Memory => self.parse_memory(),
            TokenKind::If => self.parse_if(),
            TokenKind::While => self.parse_while(),
            TokenKind::For => self.parse_for(),
            TokenKind::Repeat => self.parse_repeat(),
            TokenKind::Ident if matches!(self.peek(1).kind, TokenKind::Colon) => {
                let name = self.advance();
                self.advance();
                let ty = self.parse_type()?;
                self.expect(TokenKind::Eq, "expected '=' after type annotation")?;
                let value = self.parse_expr()?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt {
                    kind: StmtKind::Var { name: name.lexeme, annotation: Some(ty), value },
                    line: name.line,
                    col: name.col,
                })
            }
            _ => {
                let lhs = self.parse_expr()?;
                let assign_op = match self.peek(0).kind {
                    TokenKind::Eq => Some("="),
                    TokenKind::PlusEq => Some("+="),
                    TokenKind::MinusEq => Some("-="),
                    TokenKind::StarEq => Some("*="),
                    TokenKind::SlashEq => Some("/="),
                    _ => None,
                };
                if let Some(op) = assign_op {
                    self.advance();
                    let value = self.parse_expr()?;
                    self.match_kind(&TokenKind::Newline);
                    match lhs.kind {
                        ExprKind::Ident(name) if op == "=" => Some(Stmt {
                            kind: StmtKind::Var { name, annotation: None, value },
                            line: lhs.line,
                            col: lhs.col,
                        }),
                        ExprKind::Ident(name) => Some(Stmt {
                            kind: StmtKind::Assign { target: AssignTarget::Ident(name), op: op.to_string(), value },
                            line: lhs.line,
                            col: lhs.col,
                        }),
                        ExprKind::Field { target, field } => Some(Stmt {
                            kind: StmtKind::Assign { target: AssignTarget::Field { target: *target, field }, op: op.to_string(), value },
                            line: lhs.line,
                            col: lhs.col,
                        }),
                        ExprKind::Index { target, index } => Some(Stmt {
                            kind: StmtKind::Assign { target: AssignTarget::Index { target: *target, index: *index }, op: op.to_string(), value },
                            line: lhs.line,
                            col: lhs.col,
                        }),
                        _ => {
                            self.diags.push(Diagnostic::error(lhs.line, lhs.col, "invalid assignment target"));
                            None
                        }
                    }
                } else {
                    self.match_kind(&TokenKind::Newline);
                    Some(Stmt { kind: StmtKind::Expr(lhs), line: tok.line, col: tok.col })
                }
            }
        }
    }

    fn parse_group(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let name = self.expect(TokenKind::Ident, "expected group name")?;
        self.expect(TokenKind::Colon, "expected ':' after group name")?;
        self.expect(TokenKind::Newline, "expected newline before group fields")?;
        self.skip_newlines();
        if !self.match_kind(&TokenKind::Indent) {
            self.diags.push(Diagnostic::error(kw.line, kw.col, "expected indented group fields"));
            return None;
        }
        let mut fields = Vec::new();
        self.skip_newlines();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Dedent) {
            let f = self.expect(TokenKind::Ident, "expected field name")?;
            self.expect(TokenKind::Colon, "expected ':' after field name")?;
            let ty = self.parse_type()?;
            fields.push(GroupField { name: f.lexeme, ty });
            self.match_kind(&TokenKind::Newline);
            self.skip_newlines();
        }
        self.match_kind(&TokenKind::Dedent);
        Some(Stmt { kind: StmtKind::Group { name: name.lexeme, fields }, line: kw.line, col: kw.col })
    }

    fn parse_memory(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let size = self.parse_expr()?;
        self.expect(TokenKind::Bytes, "expected 'bytes'")?;
        self.expect(TokenKind::As, "expected 'as'")?;
        let name = self.expect(TokenKind::Ident, "expected memory handle name")?;
        self.expect(TokenKind::Colon, "expected ':' before memory block")?;
        let body = self.parse_block();
        Some(Stmt { kind: StmtKind::Memory { size, name: name.lexeme, body }, line: kw.line, col: kw.col })
    }

    fn parse_repeat(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let var = self.expect(TokenKind::Ident, "expected variable after 'repeat'")?;
        self.expect(TokenKind::In, "expected 'in'")?;
        let iterable = self.parse_expr()?;
        self.expect(TokenKind::Colon, "expected ':' after repeat iterable")?;
        let body = self.parse_block();
        Some(Stmt { kind: StmtKind::Repeat { variable: var.lexeme, iterable, body }, line: kw.line, col: kw.col })
    }

    fn parse_fn(&mut self) -> Option<Stmt> {
        let def = self.advance();
        let name = self.expect(TokenKind::Ident, "expected function name")?;
        self.expect(TokenKind::LParen, "expected '('")?;
        let mut params = Vec::new();
        if !matches!(self.peek(0).kind, TokenKind::RParen) {
            loop {
                let p = self.expect(TokenKind::Ident, "expected parameter name")?;
                let mut ty = Type::Int64;
                if self.match_kind(&TokenKind::Colon) {
                    if let Some(t) = self.parse_type() { ty = t; }
                }
                params.push(Param { name: p.lexeme, ty });
                if !self.match_kind(&TokenKind::Comma) { break; }
            }
        }
        self.expect(TokenKind::RParen, "expected ')'")?;
        let return_type = if self.match_kind(&TokenKind::Arrow) {
            self.parse_type().unwrap_or(Type::Void)
        } else {
            Type::Void
        };
        self.expect(TokenKind::Colon, "expected ':' before function body")?;
        let body = self.parse_block();
        Some(Stmt { kind: StmtKind::Fn { name: name.lexeme, params, return_type, body }, line: def.line, col: def.col })
    }

    fn parse_if(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let condition = self.parse_expr()?;
        self.expect(TokenKind::Colon, "expected ':' after if condition")?;
        let then_body = self.parse_block();
        let mut elifs = Vec::new();
        self.skip_newlines();
        while matches!(self.peek(0).kind, TokenKind::Elif) {
            self.advance();
            let c = self.parse_expr()?;
            self.expect(TokenKind::Colon, "expected ':' after elif condition")?;
            elifs.push((c, self.parse_block()));
            self.skip_newlines();
        }
        let else_body = if self.match_kind(&TokenKind::Else) {
            self.expect(TokenKind::Colon, "expected ':' after else")?;
            self.parse_block()
        } else {
            Vec::new()
        };
        Some(Stmt { kind: StmtKind::If { condition, then_body, elifs, else_body }, line: kw.line, col: kw.col })
    }

    fn parse_while(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let condition = self.parse_expr()?;
        self.expect(TokenKind::Colon, "expected ':' after while condition")?;
        let body = self.parse_block();
        Some(Stmt { kind: StmtKind::While { condition, body }, line: kw.line, col: kw.col })
    }

    fn parse_for(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let var = self.expect(TokenKind::Ident, "expected loop variable")?;
        self.expect(TokenKind::In, "expected 'in'")?;
        let start = self.parse_expr()?;
        let inclusive = if self.match_kind(&TokenKind::DotDotEq) {
            true
        } else {
            self.expect(TokenKind::DotDot, "expected '..' or '..='")?;
            false
        };
        let end = self.parse_expr()?;
        self.expect(TokenKind::Colon, "expected ':' after for range")?;
        let body = self.parse_block();
        Some(Stmt { kind: StmtKind::For { variable: var.lexeme, start, end, inclusive, body }, line: kw.line, col: kw.col })
    }

    fn parse_expr(&mut self) -> Option<Expr> { self.parse_binary(0) }

    fn parse_binary(&mut self, min_prec: u8) -> Option<Expr> {
        let mut left = self.parse_unary()?;
        loop {
            let prec = match self.peek(0).kind {
                TokenKind::Or => 1,
                TokenKind::And => 2,
                TokenKind::EqEq | TokenKind::Neq => 3,
                TokenKind::Lt | TokenKind::Lte | TokenKind::Gt | TokenKind::Gte => 4,
                TokenKind::Plus | TokenKind::Minus => 5,
                TokenKind::Star | TokenKind::Slash | TokenKind::Percent => 6,
                _ => break,
            };
            if prec < min_prec { break; }
            let op = self.advance();
            let right = self.parse_binary(prec + 1)?;
            left = Expr {
                line: op.line,
                col: op.col,
                kind: ExprKind::Binary { op: op.lexeme, left: Box::new(left), right: Box::new(right) },
            };
        }
        Some(left)
    }

    fn parse_unary(&mut self) -> Option<Expr> {
        if matches!(self.peek(0).kind, TokenKind::Minus | TokenKind::Not) {
            let op = self.advance();
            let operand = self.parse_unary()?;
            return Some(Expr { line: op.line, col: op.col, kind: ExprKind::Unary { op: op.lexeme, operand: Box::new(operand) } });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Option<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.match_kind(&TokenKind::Dot) {
                let member = self.expect(TokenKind::Ident, "expected field or method name after '.'")?;
                if self.match_kind(&TokenKind::LParen) {
                    let mut args = Vec::new();
                    if !matches!(self.peek(0).kind, TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if !self.match_kind(&TokenKind::Comma) { break; }
                        }
                    }
                    self.expect(TokenKind::RParen, "expected ')' after method arguments")?;
                    expr = Expr { line: member.line, col: member.col, kind: ExprKind::Method { target: Box::new(expr), name: member.lexeme, args } };
                } else {
                    expr = Expr { line: member.line, col: member.col, kind: ExprKind::Field { target: Box::new(expr), field: member.lexeme } };
                }
                continue;
            }
            if self.match_kind(&TokenKind::LBracket) {
                let index = self.parse_expr()?;
                let end_tok = self.expect(TokenKind::RBracket, "expected ']'")?;
                expr = Expr { line: end_tok.line, col: end_tok.col, kind: ExprKind::Index { target: Box::new(expr), index: Box::new(index) } };
                continue;
            }
            break;
        }
        Some(expr)
    }

    fn parse_primary(&mut self) -> Option<Expr> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Int => {
                self.advance();
                Some(Expr { kind: ExprKind::Int(tok.lexeme.parse::<i64>().unwrap_or(0)), line: tok.line, col: tok.col })
            }
            TokenKind::Float => {
                self.advance();
                Some(Expr { kind: ExprKind::Float(tok.lexeme.parse::<f64>().unwrap_or(0.0)), line: tok.line, col: tok.col })
            }
            TokenKind::Bool => {
                self.advance();
                Some(Expr { kind: ExprKind::Bool(tok.lexeme == "true"), line: tok.line, col: tok.col })
            }
            TokenKind::Str => {
                self.advance();
                Some(Expr { kind: ExprKind::Str(tok.lexeme), line: tok.line, col: tok.col })
            }
            TokenKind::InterpStr(segments) => {
                self.advance();
                let mut parts = Vec::new();
                for seg in segments {
                    match seg {
                        InterpSegment::Text(t) => parts.push(InterpPart::Text(t)),
                        InterpSegment::Expr(src) => match lexer::tokenize(&src) {
                            Ok(sub_toks) => {
                                let mut sub = Parser::new(&sub_toks);
                                if let Some(e) = sub.parse_expr() { parts.push(InterpPart::Expr(e)); }
                                self.diags.extend(sub.diags);
                            }
                            Err(e) => self.diags.extend(e),
                        },
                    }
                }
                Some(Expr { kind: ExprKind::Interp(parts), line: tok.line, col: tok.col })
            }
            TokenKind::LBracket => {
                self.advance();
                let mut items = Vec::new();
                if !matches!(self.peek(0).kind, TokenKind::RBracket) {
                    loop {
                        items.push(self.parse_expr()?);
                        if !self.match_kind(&TokenKind::Comma) { break; }
                    }
                }
                self.expect(TokenKind::RBracket, "expected ']'")?;
                Some(Expr { kind: ExprKind::List(items), line: tok.line, col: tok.col })
            }
            TokenKind::Ident => {
                self.advance();
                if self.match_kind(&TokenKind::LParen) {
                    let mut args = Vec::new();
                    if !matches!(self.peek(0).kind, TokenKind::RParen) {
                        loop {
                            if matches!(self.peek(0).kind, TokenKind::Ident) && matches!(self.peek(1).kind, TokenKind::Colon) {
                                let name = self.advance();
                                self.advance();
                                let value = self.parse_expr()?;
                                args.push(NamedArg { name: Some(name.lexeme), value });
                            } else {
                                let value = self.parse_expr()?;
                                args.push(NamedArg { name: None, value });
                            }
                            if !self.match_kind(&TokenKind::Comma) { break; }
                        }
                    }
                    self.expect(TokenKind::RParen, "expected ')' after arguments")?;
                    Some(Expr { kind: ExprKind::Call { callee: tok.lexeme, args }, line: tok.line, col: tok.col })
                } else {
                    Some(Expr { kind: ExprKind::Ident(tok.lexeme), line: tok.line, col: tok.col })
                }
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                self.expect(TokenKind::RParen, "expected ')'")?;
                Some(inner)
            }
            _ => {
                self.diags.push(Diagnostic::error(tok.line, tok.col, format!("unexpected token '{}'", tok.lexeme)));
                None
            }
        }
    }
}

pub fn parse(tokens: &[Token]) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser::new(tokens);
    let program = parser.parse_program();
    if parser.diags.is_empty() { Ok(program) } else { Err(parser.diags) }
}
`,
  },
  {
    path: 'src/typecheck.rs',
    language: 'rust',
    description: 'Type checker validating lists, data groups, named constructors, memory blocks, and compound assignment',
    content: `use std::collections::HashMap;
use crate::ast::{AssignTarget, Diagnostic, Expr, ExprKind, GroupField, InterpPart, Program, Stmt, StmtKind, Type};

struct FnSig {
    params: Vec<Type>,
    return_type: Type,
}

fn is_assignable(target: &Type, value: &Type) -> bool {
    if target == value { return true; }
    if target.is_int() && value.is_int() { return true; }
    if *target == Type::Float64 && (value.is_float() || value.is_int()) { return true; }
    if *target == Type::Float32 && (*value == Type::Float32 || value.is_int()) { return true; }
    false
}

fn promote(a: &Type, b: &Type) -> Type {
    if *a == Type::Float64 || *b == Type::Float64 { return Type::Float64; }
    if *a == Type::Float32 || *b == Type::Float32 { return Type::Float32; }
    if *a == Type::Int64 || *b == Type::Int64 { return Type::Int64; }
    Type::Int32
}

struct Checker {
    fns: HashMap<String, FnSig>,
    groups: HashMap<String, Vec<GroupField>>,
    scopes: Vec<HashMap<String, Type>>,
    current_ret: Type,
    in_fn: bool,
    diags: Vec<Diagnostic>,
}

impl Checker {
    fn lookup(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    fn check_expr(&mut self, expr: &Expr) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => Type::Int64,
            ExprKind::Float(_) => Type::Float64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Str(_) => Type::Str,
            ExprKind::Interp(parts) => {
                for part in parts {
                    if let InterpPart::Expr(e) = part { self.check_expr(e); }
                }
                Type::Str
            }
            ExprKind::List(items) => {
                if items.is_empty() {
                    return Type::List(Box::new(Type::Int64));
                }
                let mut elem = self.check_expr(&items[0]);
                for item in &items[1..] {
                    let it = self.check_expr(item);
                    if elem.is_numeric() && it.is_numeric() {
                        elem = promote(&elem, &it);
                    } else if elem != it {
                        self.diags.push(Diagnostic::error(
                            item.line,
                            item.col,
                            format!("list element mismatch: expected {}, got {}", elem.display_name(), it.display_name()),
                        ));
                    }
                }
                Type::List(Box::new(elem))
            }
            ExprKind::Index { target, index } => {
                let tt = self.check_expr(target);
                let it = self.check_expr(index);
                if !it.is_int() {
                    self.diags.push(Diagnostic::error(index.line, index.col, "index must be an integer"));
                }
                match tt {
                    Type::Mem => Type::Int64,
                    Type::List(elem) => *elem,
                    other => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("cannot index type {}", other.display_name())));
                        Type::Int64
                    }
                }
            }
            ExprKind::Field { target, field } => {
                let tt = self.check_expr(target);
                match tt {
                    Type::List(_) if field == "len" => Type::Int64,
                    Type::Group(name) => {
                        let found = self.groups.get(&name).and_then(|fs| fs.iter().find(|f| &f.name == field)).map(|f| f.ty.clone());
                        match found {
                            Some(t) => t,
                            None => {
                                self.diags.push(Diagnostic::error(expr.line, expr.col, format!("group '{name}' has no field '{field}'")));
                                Type::Int64
                            }
                        }
                    }
                    other => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("type {} has no field '{field}'", other.display_name())));
                        Type::Int64
                    }
                }
            }
            ExprKind::Method { target, name, args } => {
                let tt = self.check_expr(target);
                if let Type::List(elem) = tt {
                    if name == "add" && args.len() == 1 {
                        let at = self.check_expr(&args[0]);
                        if !is_assignable(&elem, &at) {
                            self.diags.push(Diagnostic::error(args[0].line, args[0].col, format!("cannot add {} to list<{}>", at.display_name(), elem.display_name())));
                        }
                        return Type::Void;
                    }
                }
                self.diags.push(Diagnostic::error(expr.line, expr.col, format!("unknown method '{name}()'")));
                Type::Void
            }
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(t) => t,
                None => {
                    self.diags.push(Diagnostic::error(expr.line, expr.col, format!("undefined variable '{name}'")));
                    Type::Int64
                }
            },
            ExprKind::Unary { op, operand } => {
                let t = self.check_expr(operand);
                if op == "-" { t } else { Type::Bool }
            }
            ExprKind::Binary { op, left, right } => {
                let lt = self.check_expr(left);
                let rt = self.check_expr(right);
                match op.as_str() {
                    "and" | "or" | "==" | "!=" | "<" | "<=" | ">" | ">=" => Type::Bool,
                    _ if lt.is_numeric() && rt.is_numeric() => promote(&lt, &rt),
                    _ => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("operator '{op}' does not support {} and {}", lt.display_name(), rt.display_name())));
                        Type::Int64
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                if let Some(fields) = self.groups.get(callee).cloned() {
                    if fields.len() != args.len() {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("group '{callee}' expects {} field(s), got {}", fields.len(), args.len())));
                    }
                    for (idx, arg) in args.iter().enumerate() {
                        let got = self.check_expr(&arg.value);
                        let expected = match &arg.name {
                            Some(n) => fields.iter().find(|f| &f.name == n),
                            None => fields.get(idx),
                        };
                        match expected {
                            Some(f) if is_assignable(&f.ty, &got) => {}
                            Some(f) => self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("field '{}' expects {}, got {}", f.name, f.ty.display_name(), got.display_name()))),
                            None => self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("unknown field in group '{callee}'"))),
                        }
                    }
                    return Type::Group(callee.clone());
                }
                let sig = self.fns.get(callee).map(|s| (s.params.clone(), s.return_type.clone()));
                match sig {
                    Some((params, ret)) => {
                        if params.len() != args.len() {
                            self.diags.push(Diagnostic::error(expr.line, expr.col, format!("function '{callee}' expects {} argument(s), got {}", params.len(), args.len())));
                        }
                        for (arg, expected) in args.iter().zip(params.iter()) {
                            let got = self.check_expr(&arg.value);
                            if !is_assignable(expected, &got) {
                                self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("argument mismatch: expected {}, got {}", expected.display_name(), got.display_name())));
                            }
                        }
                        ret
                    }
                    None => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("unknown function or group '{callee}'")));
                        Type::Int64
                    }
                }
            }
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Group { .. } => {}
            StmtKind::Var { name, annotation, value } => {
                let got = self.check_expr(value);
                if let Some(target) = annotation {
                    if !is_assignable(target, &got) {
                        self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot assign {} to '{name}' declared as {}", got.display_name(), target.display_name())));
                    }
                    self.scopes.last_mut().unwrap().insert(name.clone(), target.clone());
                } else if let Some(existing) = self.lookup(name) {
                    if !is_assignable(&existing, &got) {
                        self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot reassign '{name}' ({}) with {}", existing.display_name(), got.display_name())));
                    }
                } else {
                    self.scopes.last_mut().unwrap().insert(name.clone(), got);
                }
            }
            StmtKind::Assign { target, op, value } => {
                let rhs = self.check_expr(value);
                let target_ty = match target {
                    AssignTarget::Ident(name) => self.lookup(name).unwrap_or(Type::Int64),
                    AssignTarget::Field { target, field } => {
                        let ot = self.check_expr(target);
                        if let Type::Group(gname) = ot {
                            self.groups.get(&gname).and_then(|fs| fs.iter().find(|f| &f.name == field)).map(|f| f.ty.clone()).unwrap_or(Type::Int64)
                        } else {
                            self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot assign field '{field}' on {}", ot.display_name())));
                            Type::Int64
                        }
                    }
                    AssignTarget::Index { target, index } => {
                        let ot = self.check_expr(target);
                        self.check_expr(index);
                        match ot {
                            Type::Mem => Type::Int64,
                            Type::List(elem) => *elem,
                            _ => Type::Int64,
                        }
                    }
                };
                if op != "=" && (!target_ty.is_numeric() || !rhs.is_numeric()) {
                    self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("compound operator '{op}' requires numeric types")));
                } else if !is_assignable(&target_ty, &rhs) {
                    self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot assign {} to {}", rhs.display_name(), target_ty.display_name())));
                }
            }
            StmtKind::Memory { size, name, body } => {
                let st = self.check_expr(size);
                if !st.is_int() {
                    self.diags.push(Diagnostic::error(size.line, size.col, "memory size must be an integer"));
                }
                let mut scope = HashMap::new();
                scope.insert(name.clone(), Type::Mem);
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
            }
            StmtKind::Repeat { variable, iterable, body } => {
                let it = self.check_expr(iterable);
                let elem = match it {
                    Type::List(e) => *e,
                    other => {
                        self.diags.push(Diagnostic::error(iterable.line, iterable.col, format!("repeat requires a list, got {}", other.display_name())));
                        Type::Int64
                    }
                };
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), elem);
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
            }
            StmtKind::Say(e) | StmtKind::Expr(e) => { self.check_expr(e); }
            StmtKind::Return(opt) => match opt {
                None if self.current_ret != Type::Void => self.diags.push(Diagnostic::error(stmt.line, stmt.col, "missing return value")),
                Some(e) if self.in_fn => {
                    let got = self.check_expr(e);
                    if !is_assignable(&self.current_ret, &got) {
                        self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("return mismatch: expected {}, got {}", self.current_ret.display_name(), got.display_name())));
                    }
                }
                _ => {}
            },
            StmtKind::Fn { params, return_type, body, .. } => {
                let prev_ret = self.current_ret.clone();
                let prev_fn = self.in_fn;
                self.current_ret = return_type.clone();
                self.in_fn = true;
                let mut scope = HashMap::new();
                for p in params { scope.insert(p.name.clone(), p.ty.clone()); }
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
                self.current_ret = prev_ret;
                self.in_fn = prev_fn;
            }
            StmtKind::If { condition, then_body, elifs, else_body } => {
                self.check_expr(condition);
                for s in then_body { self.check_stmt(s); }
                for (c, b) in elifs {
                    self.check_expr(c);
                    for s in b { self.check_stmt(s); }
                }
                for s in else_body { self.check_stmt(s); }
            }
            StmtKind::While { condition, body } => {
                self.check_expr(condition);
                for s in body { self.check_stmt(s); }
            }
            StmtKind::For { variable, start, end, body, .. } => {
                self.check_expr(start);
                self.check_expr(end);
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), Type::Int64);
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
            }
        }
    }
}

pub fn check(program: &Program) -> Result<(), Vec<Diagnostic>> {
    let mut checker = Checker {
        fns: HashMap::new(),
        groups: HashMap::new(),
        scopes: vec![HashMap::new()],
        current_ret: Type::Void,
        in_fn: false,
        diags: Vec::new(),
    };

    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::Group { name, fields } => { checker.groups.insert(name.clone(), fields.clone()); }
            StmtKind::Fn { name, params, return_type, .. } => {
                checker.fns.insert(name.clone(), FnSig { params: params.iter().map(|p| p.ty.clone()).collect(), return_type: return_type.clone() });
            }
            _ => {}
        }
    }

    for stmt in &program.statements { checker.check_stmt(stmt); }
    if checker.diags.is_empty() { Ok(()) } else { Err(checker.diags) }
}
`,
  },
  {
    path: 'src/codegen.rs',
    language: 'rust',
    description: 'Modern opaque-pointer LLVM IR (.ll) emitter for lists, structs, scoped memory auto-free, and clang -O3',
    content: `use std::collections::HashMap;
use std::fmt::Write;
use crate::ast::{AssignTarget, Expr, ExprKind, GroupField, InterpPart, Program, Stmt, StmtKind, Type};

struct Slot {
    ptr: String,
    ty: Type,
}

struct Emitter {
    type_defs: Vec<String>,
    globals: Vec<String>,
    functions: Vec<String>,
    body: Vec<String>,
    scopes: Vec<HashMap<String, Slot>>,
    mem_cleanup: Vec<String>,
    groups: HashMap<String, Vec<GroupField>>,
    fn_sigs: HashMap<String, (Vec<Type>, Type)>,
    str_id: usize,
    reg_id: usize,
    lbl_id: usize,
    terminated: bool,
    uses_list: bool,
    uses_memory: bool,
}

fn escape_llvm(s: &str) -> (String, usize) {
    let mut out = String::new();
    let mut len = 0;
    for b in s.bytes() {
        match b {
            b'\\n' => { out.push_str("\\\\0A"); len += 1; }
            b'\\t' => { out.push_str("\\\\09"); len += 1; }
            b'"'  => { out.push_str("\\\\22"); len += 1; }
            b'\\\\' => { out.push_str("\\\\5C"); len += 1; }
            32..=126 => { out.push(b as char); len += 1; }
            other => { let _ = write!(out, "\\\\{other:02X}"); len += 1; }
        }
    }
    out.push_str("\\\\00");
    (out, len + 1)
}

impl Emitter {
    fn next_reg(&mut self) -> String {
        let r = format!("%t{}", self.reg_id);
        self.reg_id += 1;
        r
    }

    fn next_lbl(&mut self, prefix: &str) -> String {
        let l = format!("{prefix}.{}", self.lbl_id);
        self.lbl_id += 1;
        l
    }

    fn intern(&mut self, text: &str, prefix: &str) -> String {
        let name = format!("@{prefix}.{}", self.str_id);
        self.str_id += 1;
        let (escaped, len) = escape_llvm(text);
        self.globals.push(format!("{name} = private unnamed_addr constant [{len} x i8] c\\"{escaped}\\", align 1"));
        name
    }

    fn lookup(&self, name: &str) -> Option<(String, Type)> {
        for s in self.scopes.iter().rev() {
            if let Some(slot) = s.get(name) {
                return Some((slot.ptr.clone(), slot.ty.clone()));
            }
        }
        None
    }

    fn coerce(&mut self, reg: String, from: &Type, to: &Type) -> String {
        if from == to { return reg; }
        let r = self.next_reg();
        let line = match (from, to) {
            (Type::Int64, Type::Int32) => format!("{r} = trunc i64 {reg} to i32"),
            (Type::Int32, Type::Int64) => format!("{r} = sext i32 {reg} to i64"),
            (f, t) if f.is_int() && t.is_float() => format!("{r} = sitofp {} {reg} to {}", f.llvm_name(), t.llvm_name()),
            (Type::Float64, Type::Float32) => format!("{r} = fptrunc double {reg} to float"),
            (Type::Float32, Type::Float64) => format!("{r} = fpext float {reg} to double"),
            _ => return reg,
        };
        self.body.push(format!("  {line}"));
        r
    }

    fn emit_list_add(&mut self, list_ptr: &str, elem_ty: &Type, val_reg: String, val_ty: &Type) {
        self.uses_list = true;
        let elem_llvm = elem_ty.llvm_name();
        let elem_size = elem_ty.byte_size();
        let cv = self.coerce(val_reg, val_ty, elem_ty);

        let data_pp = self.next_reg();
        let len_p = self.next_reg();
        let cap_p = self.next_reg();
        self.body.push(format!("  {data_pp} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 0"));
        self.body.push(format!("  {len_p} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 1"));
        self.body.push(format!("  {cap_p} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 2"));

        let len = self.next_reg();
        let cap = self.next_reg();
        let need_grow = self.next_reg();
        self.body.push(format!("  {len} = load i64, ptr {len_p}"));
        self.body.push(format!("  {cap} = load i64, ptr {cap_p}"));
        self.body.push(format!("  {need_grow} = icmp sge i64 {len}, {cap}"));

        let grow_lbl = self.next_lbl("list.grow");
        let store_lbl = self.next_lbl("list.store");
        self.body.push(format!("  br i1 {need_grow}, label %{grow_lbl}, label %{store_lbl}"));

        self.body.push(format!("{grow_lbl}:"));
        let is_zero = self.next_reg();
        let doubled = self.next_reg();
        let new_cap = self.next_reg();
        let new_bytes = self.next_reg();
        let old_data = self.next_reg();
        let new_data = self.next_reg();
        self.body.push(format!("  {is_zero} = icmp eq i64 {cap}, 0"));
        self.body.push(format!("  {doubled} = mul i64 {cap}, 2"));
        self.body.push(format!("  {new_cap} = select i1 {is_zero}, i64 4, i64 {doubled}"));
        self.body.push(format!("  {new_bytes} = mul i64 {new_cap}, {elem_size}"));
        self.body.push(format!("  {old_data} = load ptr, ptr {data_pp}"));
        self.body.push(format!("  {new_data} = call ptr @realloc(ptr {old_data}, i64 {new_bytes})"));
        self.body.push(format!("  store ptr {new_data}, ptr {data_pp}"));
        self.body.push(format!("  store i64 {new_cap}, ptr {cap_p}"));
        self.body.push(format!("  br label %{store_lbl}"));

        self.body.push(format!("{store_lbl}:"));
        let cur_data = self.next_reg();
        let slot_ptr = self.next_reg();
        let next_len = self.next_reg();
        self.body.push(format!("  {cur_data} = load ptr, ptr {data_pp}"));
        self.body.push(format!("  {slot_ptr} = getelementptr inbounds {elem_llvm}, ptr {cur_data}, i64 {len}"));
        self.body.push(format!("  store {elem_llvm} {cv}, ptr {slot_ptr}"));
        self.body.push(format!("  {next_len} = add i64 {len}, 1"));
        self.body.push(format!("  store i64 {next_len}, ptr {len_p}"));
    }

    fn emit_expr_ptr(&mut self, expr: &Expr) -> Option<(String, Type, bool)> {
        match &expr.kind {
            ExprKind::Ident(name) => self.lookup(name).map(|(p, t)| (p, t, false)),
            ExprKind::Field { target, field } => {
                let (base_ptr, base_ty, _) = self.emit_expr_ptr(target)?;
                if let Type::Group(gname) = base_ty {
                    let fields = self.groups.get(&gname)?.clone();
                    let (idx, f) = fields.iter().enumerate().find(|(_, f)| &f.name == field)?;
                    let gep = self.next_reg();
                    self.body.push(format!("  {gep} = getelementptr inbounds %{gname}, ptr {base_ptr}, i32 0, i32 {idx}"));
                    return Some((gep, f.ty.clone(), false));
                }
                None
            }
            ExprKind::Index { target, index } => {
                let (iv, it) = self.emit_expr(index);
                let idx64 = self.coerce(iv, &it, &Type::Int64);
                let (base_ptr, base_ty, _) = self.emit_expr_ptr(target)?;
                match base_ty {
                    Type::Mem => {
                        let raw_ptr = self.next_reg();
                        let gep = self.next_reg();
                        self.body.push(format!("  {raw_ptr} = load ptr, ptr {base_ptr}"));
                        self.body.push(format!("  {gep} = getelementptr inbounds i8, ptr {raw_ptr}, i64 {idx64}"));
                        Some((gep, Type::Int64, true))
                    }
                    Type::List(elem) => {
                        let list_ptr = self.next_reg();
                        let data_pp = self.next_reg();
                        let data = self.next_reg();
                        let gep = self.next_reg();
                        self.body.push(format!("  {list_ptr} = load ptr, ptr {base_ptr}"));
                        self.body.push(format!("  {data_pp} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 0"));
                        self.body.push(format!("  {data} = load ptr, ptr {data_pp}"));
                        self.body.push(format!("  {gep} = getelementptr inbounds {}, ptr {data}, i64 {idx64}", elem.llvm_name()));
                        Some((gep, *elem, false))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn infer_list_elem(&self, items: &[Expr]) -> Type {
        let Some(first) = items.first() else { return Type::Int64; };
        match &first.kind {
            ExprKind::Float(_) => Type::Float64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Str(_) | ExprKind::Interp(_) => Type::Str,
            ExprKind::Ident(n) => self.lookup(n).map(|(_, t)| t).unwrap_or(Type::Int64),
            ExprKind::Call { callee, .. } if self.groups.contains_key(callee) => Type::Group(callee.clone()),
            _ => Type::Int64,
        }
    }

    fn emit_expr(&mut self, expr: &Expr) -> (String, Type) {
        match &expr.kind {
            ExprKind::Int(v) => (v.to_string(), Type::Int64),
            ExprKind::Float(v) => {
                let s = format!("{v}");
                let lit = if s.contains('.') || s.contains('e') { s } else { format!("{s}.0") };
                (lit, Type::Float64)
            }
            ExprKind::Bool(b) => (if *b { "1" } else { "0" }.to_string(), Type::Bool),
            ExprKind::Str(s) => (self.intern(s, ".str"), Type::Str),
            ExprKind::Interp(_) => (self.intern("<interp>", ".str"), Type::Str),
            ExprKind::List(items) => {
                self.uses_list = true;
                let elem_ty = self.infer_list_elem(items);
                let init_cap = items.len().max(4) as i64;
                let elem_size = elem_ty.byte_size();
                let header = self.next_reg();
                let data = self.next_reg();
                let f0 = self.next_reg();
                let f1 = self.next_reg();
                let f2 = self.next_reg();
                self.body.push(format!("  {header} = call ptr @malloc(i64 24)"));
                self.body.push(format!("  {data} = call ptr @malloc(i64 {})", init_cap * elem_size));
                self.body.push(format!("  {f0} = getelementptr inbounds %IList, ptr {header}, i32 0, i32 0"));
                self.body.push(format!("  store ptr {data}, ptr {f0}"));
                self.body.push(format!("  {f1} = getelementptr inbounds %IList, ptr {header}, i32 0, i32 1"));
                self.body.push(format!("  store i64 0, ptr {f1}"));
                self.body.push(format!("  {f2} = getelementptr inbounds %IList, ptr {header}, i32 0, i32 2"));
                self.body.push(format!("  store i64 {init_cap}, ptr {f2}"));
                for item in items {
                    let (vr, vt) = self.emit_expr(item);
                    self.emit_list_add(&header, &elem_ty, vr, &vt);
                }
                (header, Type::List(Box::new(elem_ty)))
            }
            ExprKind::Index { .. } => {
                let Some((ptr, ty, is_byte)) = self.emit_expr_ptr(expr) else {
                    return ("0".to_string(), Type::Int64);
                };
                if is_byte {
                    let raw = self.next_reg();
                    let ext = self.next_reg();
                    self.body.push(format!("  {raw} = load i8, ptr {ptr}"));
                    self.body.push(format!("  {ext} = zext i8 {raw} to i64"));
                    return (ext, Type::Int64);
                }
                let r = self.next_reg();
                self.body.push(format!("  {r} = load {}, ptr {ptr}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Field { target, field } => {
                if field == "len" {
                    if let Some((bp, Type::List(_), _)) = self.emit_expr_ptr(target) {
                        self.uses_list = true;
                        let list_ptr = self.next_reg();
                        let len_p = self.next_reg();
                        let len = self.next_reg();
                        self.body.push(format!("  {list_ptr} = load ptr, ptr {bp}"));
                        self.body.push(format!("  {len_p} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 1"));
                        self.body.push(format!("  {len} = load i64, ptr {len_p}"));
                        return (len, Type::Int64);
                    }
                }
                let Some((ptr, ty, _)) = self.emit_expr_ptr(expr) else {
                    return ("0".to_string(), Type::Int64);
                };
                let r = self.next_reg();
                self.body.push(format!("  {r} = load {}, ptr {ptr}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Method { target, name, args } => {
                if name == "add" && args.len() == 1 {
                    if let Some((bp, Type::List(elem), _)) = self.emit_expr_ptr(target) {
                        let list_ptr = self.next_reg();
                        self.body.push(format!("  {list_ptr} = load ptr, ptr {bp}"));
                        let (vr, vt) = self.emit_expr(&args[0]);
                        self.emit_list_add(&list_ptr, &elem, vr, &vt);
                    }
                }
                (String::new(), Type::Void)
            }
            ExprKind::Ident(name) => {
                let Some((ptr, ty)) = self.lookup(name) else {
                    return ("0".to_string(), Type::Int64);
                };
                let r = self.next_reg();
                self.body.push(format!("  {r} = load {}, ptr {ptr}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Unary { op, operand } => {
                let (v, ty) = self.emit_expr(operand);
                let r = self.next_reg();
                if op == "-" {
                    if ty.is_float() { self.body.push(format!("  {r} = fneg {} {v}", ty.llvm_name())); }
                    else { self.body.push(format!("  {r} = sub {} 0, {v}", ty.llvm_name())); }
                    (r, ty)
                } else {
                    self.body.push(format!("  {r} = xor i1 {v}, true"));
                    (r, Type::Bool)
                }
            }
            ExprKind::Binary { op, left, right } => {
                let (lr, lt) = self.emit_expr(left);
                let (rr, rt) = self.emit_expr(right);
                if op == "and" || op == "or" {
                    let r = self.next_reg();
                    self.body.push(format!("  {r} = {op} i1 {lr}, {rr}"));
                    return (r, Type::Bool);
                }
                let ty = if lt == Type::Float64 || rt == Type::Float64 { Type::Float64 }
                else if lt == Type::Float32 || rt == Type::Float32 { Type::Float32 }
                else if lt == Type::Int32 && rt == Type::Int32 { Type::Int32 }
                else { Type::Int64 };
                let lv = self.coerce(lr, &lt, &ty);
                let rv = self.coerce(rr, &rt, &ty);
                let r = self.next_reg();
                if matches!(op.as_str(), "==" | "!=" | "<" | "<=" | ">" | ">=") {
                    let pred = match (ty.is_float(), op.as_str()) {
                        (true, "==") => "fcmp oeq", (true, "!=") => "fcmp one",
                        (true, "<") => "fcmp olt",  (true, "<=") => "fcmp ole",
                        (true, ">") => "fcmp ogt",  (true, ">=") => "fcmp oge",
                        (false, "==") => "icmp eq", (false, "!=") => "icmp ne",
                        (false, "<") => "icmp slt", (false, "<=") => "icmp sle",
                        (false, ">") => "icmp sgt", _ => "icmp sge",
                    };
                    self.body.push(format!("  {r} = {pred} {} {lv}, {rv}", ty.llvm_name()));
                    return (r, Type::Bool);
                }
                let instr = match (ty.is_float(), op.as_str()) {
                    (true, "+") => "fadd", (true, "-") => "fsub", (true, "*") => "fmul", (true, "/") => "fdiv", (true, "%") => "frem",
                    (false, "+") => "add", (false, "-") => "sub", (false, "*") => "mul", (false, "/") => "sdiv", _ => "srem",
                };
                self.body.push(format!("  {r} = {instr} {} {lv}, {rv}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Call { callee, args } => {
                if let Some(fields) = self.groups.get(callee).cloned() {
                    let tmp = self.next_reg();
                    self.body.push(format!("  {tmp} = alloca %{callee}"));
                    for (idx, f) in fields.iter().enumerate() {
                        let arg = args.iter().find(|a| a.name.as_deref() == Some(f.name.as_str())).or_else(|| args.get(idx));
                        if let Some(a) = arg {
                            let (vr, vt) = self.emit_expr(&a.value);
                            let cv = self.coerce(vr, &vt, &f.ty);
                            let gep = self.next_reg();
                            self.body.push(format!("  {gep} = getelementptr inbounds %{callee}, ptr {tmp}, i32 0, i32 {idx}"));
                            self.body.push(format!("  store {} {cv}, ptr {gep}", f.ty.llvm_name()));
                        }
                    }
                    let loaded = self.next_reg();
                    self.body.push(format!("  {loaded} = load %{callee}, ptr {tmp}"));
                    return (loaded, Type::Group(callee.clone()));
                }
                let (params, ret) = self.fn_sigs.get(callee).cloned().unwrap_or((vec![], Type::Void));
                let mut rendered = Vec::new();
                for (i, arg) in args.iter().enumerate() {
                    let (v, ty) = self.emit_expr(&arg.value);
                    let target = params.get(i).cloned().unwrap_or_else(|| ty.clone());
                    let coerced = self.coerce(v, &ty, &target);
                    rendered.push(format!("{} {coerced}", target.llvm_name()));
                }
                if ret == Type::Void {
                    self.body.push(format!("  call void @{callee}({})", rendered.join(", ")));
                    (String::new(), Type::Void)
                } else {
                    let r = self.next_reg();
                    self.body.push(format!("  {r} = call {} @{callee}({})", ret.llvm_name(), rendered.join(", ")));
                    (r, ret)
                }
            }
        }
    }

    fn emit_say(&mut self, expr: &Expr) {
        let mut fmt = String::new();
        let mut args = Vec::new();

        if let ExprKind::Interp(parts) = &expr.kind {
            for part in parts {
                match part {
                    InterpPart::Text(t) => fmt.push_str(&t.replace('%', "%%")),
                    InterpPart::Expr(e) => {
                        let (reg, ty) = self.emit_expr(e);
                        self.push_printf_arg(&mut fmt, &mut args, reg, &ty);
                    }
                }
            }
        } else {
            let (reg, ty) = self.emit_expr(expr);
            self.push_printf_arg(&mut fmt, &mut args, reg, &ty);
        }

        fmt.push('\\n');
        let fmt_global = self.intern(&fmt, ".fmt");
        let r = self.next_reg();
        if args.is_empty() {
            self.body.push(format!("  {r} = call i32 (ptr, ...) @printf(ptr {fmt_global})"));
        } else {
            self.body.push(format!("  {r} = call i32 (ptr, ...) @printf(ptr {fmt_global}, {})", args.join(", ")));
        }
    }

    fn push_printf_arg(&mut self, fmt: &mut String, args: &mut Vec<String>, reg: String, ty: &Type) {
        match ty {
            Type::Str => { fmt.push_str("%s"); args.push(format!("ptr {reg}")); }
            Type::Int32 => { fmt.push_str("%d"); args.push(format!("i32 {reg}")); }
            Type::Int64 => { fmt.push_str("%lld"); args.push(format!("i64 {reg}")); }
            Type::Float32 => {
                fmt.push_str("%g");
                let ext = self.next_reg();
                self.body.push(format!("  {ext} = fpext float {reg} to double"));
                args.push(format!("double {ext}"));
            }
            Type::Float64 => { fmt.push_str("%g"); args.push(format!("double {reg}")); }
            Type::Bool => {
                fmt.push_str("%s");
                let t_str = self.intern("true", ".bool_t");
                let f_str = self.intern("false", ".bool_f");
                let sel = self.next_reg();
                self.body.push(format!("  {sel} = select i1 {reg}, ptr {t_str}, ptr {f_str}"));
                args.push(format!("ptr {sel}"));
            }
            _ => { fmt.push_str("%p"); args.push(format!("ptr {reg}")); }
        }
    }

    fn emit_cleanup_memory(&mut self) {
        let slots = self.mem_cleanup.clone();
        for slot in slots.iter().rev() {
            let p = self.next_reg();
            self.body.push(format!("  {p} = load ptr, ptr {slot}"));
            self.body.push(format!("  call void @free(ptr {p})"));
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt) {
        if self.terminated { return; }
        match &stmt.kind {
            StmtKind::Group { .. } | StmtKind::Fn { .. } => {}
            StmtKind::Var { name, annotation, value } => {
                let (v, vt) = self.emit_expr(value);
                if annotation.is_none() {
                    if let Some((ptr, existing_ty)) = self.lookup(name) {
                        let cv = self.coerce(v, &vt, &existing_ty);
                        self.body.push(format!("  store {} {cv}, ptr {ptr}", existing_ty.llvm_name()));
                        return;
                    }
                }
                let ty = annotation.clone().unwrap_or_else(|| vt.clone());
                let cv = self.coerce(v, &vt, &ty);
                let ptr = self.next_reg();
                self.body.push(format!("  {ptr} = alloca {}", ty.llvm_name()));
                self.body.push(format!("  store {} {cv}, ptr {ptr}", ty.llvm_name()));
                self.scopes.last_mut().unwrap().insert(name.clone(), Slot { ptr, ty });
            }
            StmtKind::Assign { target, op, value } => {
                let (rv, rt) = self.emit_expr(value);
                let ptr_info = match target {
                    AssignTarget::Ident(n) => self.lookup(n).map(|(p, t)| (p, t, false)),
                    AssignTarget::Field { target, field } => {
                        let e = Expr { kind: ExprKind::Field { target: Box::new(target.clone()), field: field.clone() }, line: stmt.line, col: stmt.col };
                        self.emit_expr_ptr(&e)
                    }
                    AssignTarget::Index { target, index } => {
                        let e = Expr { kind: ExprKind::Index { target: Box::new(target.clone()), index: Box::new(index.clone()) }, line: stmt.line, col: stmt.col };
                        self.emit_expr_ptr(&e)
                    }
                };
                let Some((ptr, ty, is_byte)) = ptr_info else { return; };
                if is_byte {
                    let next_v = if op == "=" {
                        self.coerce(rv, &rt, &Type::Int64)
                    } else {
                        let raw = self.next_reg();
                        let cur = self.next_reg();
                        let res = self.next_reg();
                        let cr = self.coerce(rv, &rt, &Type::Int64);
                        let instr = match op.as_str() { "+=" => "add", "-=" => "sub", "*=" => "mul", _ => "sdiv" };
                        self.body.push(format!("  {raw} = load i8, ptr {ptr}"));
                        self.body.push(format!("  {cur} = zext i8 {raw} to i64"));
                        self.body.push(format!("  {res} = {instr} i64 {cur}, {cr}"));
                        res
                    };
                    let b = self.next_reg();
                    self.body.push(format!("  {b} = trunc i64 {next_v} to i8"));
                    self.body.push(format!("  store i8 {b}, ptr {ptr}"));
                    return;
                }
                let lt = ty.llvm_name();
                if op == "=" {
                    let cv = self.coerce(rv, &rt, &ty);
                    self.body.push(format!("  store {lt} {cv}, ptr {ptr}"));
                    return;
                }
                let cur = self.next_reg();
                let res = self.next_reg();
                let cr = self.coerce(rv, &rt, &ty);
                let instr = match (ty.is_float(), op.as_str()) {
                    (true, "+=") => "fadd", (true, "-=") => "fsub", (true, "*=") => "fmul", (true, _) => "fdiv",
                    (false, "+=") => "add", (false, "-=") => "sub", (false, "*=") => "mul", (false, _) => "sdiv",
                };
                self.body.push(format!("  {cur} = load {lt}, ptr {ptr}"));
                self.body.push(format!("  {res} = {instr} {lt} {cur}, {cr}"));
                self.body.push(format!("  store {lt} {res}, ptr {ptr}"));
            }
            StmtKind::Memory { size, name, body } => {
                self.uses_memory = true;
                let (sv, st) = self.emit_expr(size);
                let s64 = self.coerce(sv, &st, &Type::Int64);
                let mem_ptr = self.next_reg();
                let slot = self.next_reg();
                self.body.push(format!("  {mem_ptr} = call ptr @calloc(i64 1, i64 {s64})"));
                self.body.push(format!("  {slot} = alloca ptr"));
                self.body.push(format!("  store ptr {mem_ptr}, ptr {slot}"));
                let mut scope = HashMap::new();
                scope.insert(name.clone(), Slot { ptr: slot.clone(), ty: Type::Mem });
                self.scopes.push(scope);
                self.mem_cleanup.push(slot.clone());
                for s in body { self.emit_stmt(s); }
                self.mem_cleanup.pop();
                self.scopes.pop();
                if !self.terminated {
                    let fp = self.next_reg();
                    self.body.push(format!("  {fp} = load ptr, ptr {slot}"));
                    self.body.push(format!("  call void @free(ptr {fp})"));
                }
            }
            StmtKind::Repeat { variable, iterable, body } => {
                self.uses_list = true;
                let (list_reg, list_ty) = self.emit_expr(iterable);
                let elem_ty = match list_ty {
                    Type::List(e) => *e,
                    _ => Type::Int64,
                };
                let elem_llvm = elem_ty.llvm_name();
                let idx_slot = self.next_reg();
                self.body.push(format!("  {idx_slot} = alloca i64"));
                self.body.push(format!("  store i64 0, ptr {idx_slot}"));
                let cond_lbl = self.next_lbl("repeat.cond");
                let body_lbl = self.next_lbl("repeat.body");
                let step_lbl = self.next_lbl("repeat.step");
                let end_lbl = self.next_lbl("repeat.end");
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{cond_lbl}:"));
                let idx = self.next_reg();
                let len_p = self.next_reg();
                let len = self.next_reg();
                let cmp = self.next_reg();
                self.body.push(format!("  {idx} = load i64, ptr {idx_slot}"));
                self.body.push(format!("  {len_p} = getelementptr inbounds %IList, ptr {list_reg}, i32 0, i32 1"));
                self.body.push(format!("  {len} = load i64, ptr {len_p}"));
                self.body.push(format!("  {cmp} = icmp slt i64 {idx}, {len}"));
                self.body.push(format!("  br i1 {cmp}, label %{body_lbl}, label %{end_lbl}"));
                self.body.push(format!("{body_lbl}:"));
                self.terminated = false;
                let data_pp = self.next_reg();
                let data_p = self.next_reg();
                let elem_p = self.next_reg();
                let elem_v = self.next_reg();
                let item_slot = self.next_reg();
                self.body.push(format!("  {data_pp} = getelementptr inbounds %IList, ptr {list_reg}, i32 0, i32 0"));
                self.body.push(format!("  {data_p} = load ptr, ptr {data_pp}"));
                self.body.push(format!("  {elem_p} = getelementptr inbounds {elem_llvm}, ptr {data_p}, i64 {idx}"));
                self.body.push(format!("  {elem_v} = load {elem_llvm}, ptr {elem_p}"));
                self.body.push(format!("  {item_slot} = alloca {elem_llvm}"));
                self.body.push(format!("  store {elem_llvm} {elem_v}, ptr {item_slot}"));
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), Slot { ptr: item_slot, ty: elem_ty });
                self.scopes.push(scope);
                for s in body { self.emit_stmt(s); }
                self.scopes.pop();
                if !self.terminated { self.body.push(format!("  br label %{step_lbl}")); }
                self.body.push(format!("{step_lbl}:"));
                let c2 = self.next_reg();
                let n2 = self.next_reg();
                self.body.push(format!("  {c2} = load i64, ptr {idx_slot}"));
                self.body.push(format!("  {n2} = add i64 {c2}, 1"));
                self.body.push(format!("  store i64 {n2}, ptr {idx_slot}"));
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::Say(e) => self.emit_say(e),
            StmtKind::Return(opt) => {
                self.emit_cleanup_memory();
                match opt {
                    Some(e) => {
                        let (v, ty) = self.emit_expr(e);
                        self.body.push(format!("  ret {} {v}", ty.llvm_name()));
                    }
                    None => self.body.push("  ret void".to_string()),
                }
                self.terminated = true;
            }
            StmtKind::If { condition, then_body, elifs, else_body } => {
                let end_lbl = self.next_lbl("if.end");
                let mut branches: Vec<(&Expr, &[Stmt])> = vec![(condition, then_body)];
                for (c, b) in elifs { branches.push((c, b)); }
                for (i, (cond, b)) in branches.iter().enumerate() {
                    let (cr, _) = self.emit_expr(cond);
                    let then_lbl = self.next_lbl("if.then");
                    let next_lbl = if i + 1 == branches.len() && else_body.is_empty() { end_lbl.clone() } else { self.next_lbl("if.next") };
                    self.body.push(format!("  br i1 {cr}, label %{then_lbl}, label %{next_lbl}"));
                    self.body.push(format!("{then_lbl}:"));
                    self.terminated = false;
                    for s in *b { self.emit_stmt(s); }
                    if !self.terminated { self.body.push(format!("  br label %{end_lbl}")); }
                    if next_lbl != end_lbl {
                        self.body.push(format!("{next_lbl}:"));
                        self.terminated = false;
                    }
                }
                if !else_body.is_empty() {
                    for s in else_body { self.emit_stmt(s); }
                    if !self.terminated { self.body.push(format!("  br label %{end_lbl}")); }
                }
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::While { condition, body } => {
                let cond_lbl = self.next_lbl("while.cond");
                let body_lbl = self.next_lbl("while.body");
                let end_lbl = self.next_lbl("while.end");
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{cond_lbl}:"));
                self.terminated = false;
                let (cr, _) = self.emit_expr(condition);
                self.body.push(format!("  br i1 {cr}, label %{body_lbl}, label %{end_lbl}"));
                self.body.push(format!("{body_lbl}:"));
                self.terminated = false;
                for s in body { self.emit_stmt(s); }
                if !self.terminated { self.body.push(format!("  br label %{cond_lbl}")); }
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::For { variable, start, end, inclusive, body } => {
                let (sv, st) = self.emit_expr(start);
                let (ev, et) = self.emit_expr(end);
                let sc = self.coerce(sv, &st, &Type::Int64);
                let ec = self.coerce(ev, &et, &Type::Int64);
                let ptr = self.next_reg();
                self.body.push(format!("  {ptr} = alloca i64"));
                self.body.push(format!("  store i64 {sc}, ptr {ptr}"));
                let cond_lbl = self.next_lbl("for.cond");
                let body_lbl = self.next_lbl("for.body");
                let step_lbl = self.next_lbl("for.step");
                let end_lbl = self.next_lbl("for.end");
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{cond_lbl}:"));
                let cur = self.next_reg();
                let cmp = self.next_reg();
                let pred = if *inclusive { "sle" } else { "slt" };
                self.body.push(format!("  {cur} = load i64, ptr {ptr}"));
                self.body.push(format!("  {cmp} = icmp {pred} i64 {cur}, {ec}"));
                self.body.push(format!("  br i1 {cmp}, label %{body_lbl}, label %{end_lbl}"));
                self.body.push(format!("{body_lbl}:"));
                self.terminated = false;
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), Slot { ptr: ptr.clone(), ty: Type::Int64 });
                self.scopes.push(scope);
                for s in body { self.emit_stmt(s); }
                self.scopes.pop();
                if !self.terminated { self.body.push(format!("  br label %{step_lbl}")); }
                self.body.push(format!("{step_lbl}:"));
                let cur2 = self.next_reg();
                let next = self.next_reg();
                self.body.push(format!("  {cur2} = load i64, ptr {ptr}"));
                self.body.push(format!("  {next} = add i64 {cur2}, 1"));
                self.body.push(format!("  store i64 {next}, ptr {ptr}"));
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::Expr(e) => { self.emit_expr(e); }
        }
    }
}

pub fn emit_llvm_ir(program: &Program) -> String {
    let mut em = Emitter {
        type_defs: Vec::new(),
        globals: Vec::new(),
        functions: Vec::new(),
        body: Vec::new(),
        scopes: Vec::new(),
        mem_cleanup: Vec::new(),
        groups: HashMap::new(),
        fn_sigs: HashMap::new(),
        str_id: 0,
        reg_id: 0,
        lbl_id: 0,
        terminated: false,
        uses_list: false,
        uses_memory: false,
    };

    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::Group { name, fields } => {
                em.groups.insert(name.clone(), fields.clone());
                let field_types = fields.iter().map(|f| f.ty.llvm_name()).collect::<Vec<_>>().join(", ");
                em.type_defs.push(format!("%{name} = type {{ {field_types} }}"));
            }
            StmtKind::Fn { name, params, return_type, .. } => {
                em.fn_sigs.insert(name.clone(), (params.iter().map(|p| p.ty.clone()).collect(), return_type.clone()));
            }
            _ => {}
        }
    }

    for stmt in &program.statements {
        if let StmtKind::Fn { name, params, return_type, body } = &stmt.kind {
            em.body.clear();
            em.reg_id = 0;
            em.lbl_id = 0;
            em.terminated = false;
            em.scopes = vec![HashMap::new()];
            em.mem_cleanup.clear();
            let sig = params.iter().map(|p| format!("{} %{}.arg", p.ty.llvm_name(), p.name)).collect::<Vec<_>>().join(", ");
            for p in params {
                let slot = em.next_reg();
                em.body.push(format!("  {slot} = alloca {}", p.ty.llvm_name()));
                em.body.push(format!("  store {} %{}.arg, ptr {slot}", p.ty.llvm_name(), p.name));
                em.scopes[0].insert(p.name.clone(), Slot { ptr: slot, ty: p.ty.clone() });
            }
            for s in body { em.emit_stmt(s); }
            if !em.terminated {
                em.body.push(match return_type {
                    Type::Void => "  ret void".to_string(),
                    Type::Float32 | Type::Float64 => format!("  ret {} 0.0", return_type.llvm_name()),
                    Type::Str | Type::Mem | Type::List(_) => "  ret ptr null".to_string(),
                    _ => format!("  ret {} 0", return_type.llvm_name()),
                });
            }
            em.functions.push(format!("define {} @{name}({sig}) {{\\nentry:\\n{}\\n}}", return_type.llvm_name(), em.body.join("\\n")));
        }
    }

    em.body.clear();
    em.reg_id = 0;
    em.lbl_id = 0;
    em.terminated = false;
    em.scopes = vec![HashMap::new()];
    em.mem_cleanup.clear();
    for stmt in &program.statements {
        if !matches!(stmt.kind, StmtKind::Fn { .. } | StmtKind::Group { .. }) {
            em.emit_stmt(stmt);
        }
    }
    if !em.terminated { em.body.push("  ret i32 0".to_string()); }

    let mut out = String::new();
    let _ = writeln!(out, "; ModuleID = \\"i_lang_module\\"");
    let _ = writeln!(out, "; Generated by I v0.2 compiler (opaque pointers enabled)");
    let _ = writeln!(out, "; Compile with: clang -O3 output.ll -o program");
    let _ = writeln!(out);
    let _ = writeln!(out, "declare i32 @printf(ptr nocapture readonly, ...)");
    if em.uses_list {
        let _ = writeln!(out, "declare ptr @malloc(i64)");
        let _ = writeln!(out, "declare ptr @realloc(ptr, i64)");
    }
    if em.uses_memory {
        let _ = writeln!(out, "declare ptr @calloc(i64, i64)");
        let _ = writeln!(out, "declare void @free(ptr)");
    }
    let _ = writeln!(out);
    if em.uses_list {
        let _ = writeln!(out, "%IList = type {{ ptr, i64, i64 }}");
    }
    for td in em.type_defs { let _ = writeln!(out, "{td}"); }
    let _ = writeln!(out);
    for g in em.globals { let _ = writeln!(out, "{g}"); }
    let _ = writeln!(out);
    for f in em.functions { let _ = writeln!(out, "{f}\\n"); }
    let _ = writeln!(out, "define i32 @main() {{\\nentry:\\n{}\\n}}", em.body.join("\\n"));
    out
}
`,
  },
  {
    path: 'src/driver.rs',
    language: 'rust',
    description: 'Safe clang -O3 invocation and diagnostic printer with source highlights',
    content: `use std::path::Path;
use std::process::Command;
use crate::ast::Diagnostic;

pub fn invoke_clang(ll_path: &Path, bin_path: &Path) -> Result<(), String> {
    let output = Command::new("clang")
        .arg("-O3")
        .arg(ll_path)
        .arg("-o")
        .arg(bin_path)
        .output()
        .map_err(|err| format!("failed to launch clang (is LLVM/clang installed?): {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("clang -O3 failed:\\n{stderr}"));
    }
    Ok(())
}

pub fn report_diagnostics(path: &Path, source: &str, diags: &[Diagnostic]) {
    let lines: Vec<&str> = source.lines().collect();
    for d in diags {
        eprintln!("error: {} ({}:{}:{})", d.message, path.display(), d.line, d.col);
        if let Some(text) = lines.get(d.line.saturating_sub(1)) {
            eprintln!("  {:>4} | {}", d.line, text);
            eprintln!("       | {}^", " ".repeat(d.col.saturating_sub(1)));
        }
        if let Some(hint) = &d.hint {
            eprintln!("  hint: {hint}");
        }
    }
}
`,
  },
  {
    path: 'examples/hello.i',
    language: 'i',
    description: 'Milestone 1 greeting example demonstrating interpolation, types, and functions',
    content: `# Welcome to I v0.2
name = "Alex"
score: int32 = 42

define greet(person: str, pts: int32):
    say "Hello, {person}! Current score: {pts}"

greet(name, score)
`,
  },
  {
    path: 'examples/speed.i',
    language: 'i',
    description: 'Tight loop benchmark compiled natively by clang -O3',
    content: `# Fast integer sum benchmark
total: int64 = 0

for i in 1..=10000:
    total += i

say "Sum 1..=10000 = {total}"
`,
  },
  {
    path: 'examples/milestone2.i',
    language: 'i',
    description: 'End-to-end test covering lists, data groups, and scoped auto-freed memory blocks',
    content: `# Milestone 2: lists, data groups, and scoped memory blocks

# 1. Dynamic Lists
nums = [10, 20, 30]
nums.add(40)
say nums[0]
say nums.len

repeat item in nums:
    say item

# 2. Custom Data Groups (Structs)
group Player:
    name: str
    hp: int32
    speed: float64

hero = Player(name: "Alex", hp: 100, speed: 5.5)
hero.hp -= 10
say "{hero.name} has {hero.hp} HP"

# 3. Scoped Low-Level Memory (auto-freed at end of block)
memory 1024 bytes as box:
    box[0] = 255
    box[1] = 42
    say box[0]
    say box[1]
`,
  },
];
