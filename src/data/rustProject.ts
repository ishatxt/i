export interface ProjectFile {
  path: string;
  language: 'rust' | 'toml' | 'markdown' | 'i';
  description: string;
  content: string;
}

export const RUST_PROJECT_FILES: ProjectFile[] = [
  {
    path: 'Cargo.toml',
    language: 'toml',
    description: 'Cargo manifest for the standalone i-lang compiler (binary name: i)',
    content: `[package]
name = "i-lang"
version = "0.1.0"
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
    path: 'README.md',
    language: 'markdown',
    description: 'Build and CLI usage instructions for i-lang',
    content: `# i-lang (v0.1)

Standalone compiler for **I** (\`.i\`), written in zero-dependency Rust.
Emits clean, modern **LLVM IR (\`.ll\`)** using opaque pointers (\`ptr\`) and invokes \`clang -O3\` to produce native executables.

## Prerequisites

- Rust toolchain (\`rustc\` / \`cargo\`, edition 2021)
- \`clang\` with LLVM 15+ (opaque pointers enabled by default)

## Build

\`\`\`bash
cargo build --release
\`\`\`

## Usage

\`\`\`bash
# Emit LLVM IR (.ll) and compile natively via clang -O3
./target/release/i build examples/hello.i -o hello
./hello

# Emit only LLVM IR (.ll) without running clang
./target/release/i emit-ir examples/math.i -o math.ll

# Check syntax and types only
./target/release/i check examples/fib.i
\`\`\`

## Milestone 1 Features

- \`# comments\` (line and inline)
- Automatic type inference (\`int64\`, \`float64\`, \`str\`, \`bool\`)
- Explicit low-level types (\`int32\`, \`int64\`, \`float32\`, \`float64\`, \`bool\`, \`str\`)
- Output via \`say "Hello, {name}"\` lowered directly to \`@printf\`
- Indentation-based functions (\`define name(a: int64) -> int64:\` / \`return\`)
- Control flow (\`if\` / \`elif\` / \`else\`, \`while\`, \`for i in 0..=10\`)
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
    eprintln!("I Language Compiler v0.1");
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
    description: 'Type definitions, AST nodes, and compiler diagnostics',
    content: `#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Int32,
    Int64,
    Float32,
    Float64,
    Bool,
    Str,
    Void,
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

    pub fn llvm_name(self) -> &'static str {
        match self {
            Self::Int32 => "i32",
            Self::Int64 => "i64",
            Self::Float32 => "float",
            Self::Float64 => "double",
            Self::Bool => "i1",
            Self::Str => "ptr",
            Self::Void => "void",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Float32 => "float32",
            Self::Float64 => "float64",
            Self::Bool => "bool",
            Self::Str => "str",
            Self::Void => "void",
        }
    }

    pub fn is_int(self) -> bool {
        matches!(self, Self::Int32 | Self::Int64)
    }

    pub fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }

    pub fn is_numeric(self) -> bool {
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
        Self {
            line,
            col,
            message: message.into(),
            hint: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Text(String),
    Expr(Expr),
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
    Ident(String),
    Unary { op: String, operand: Box<Expr> },
    Binary { op: String, left: Box<Expr>, right: Box<Expr> },
    Call { callee: String, args: Vec<Expr> },
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Type,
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
    Say(Expr),
    Return(Option<Expr>),
    Fn { name: String, params: Vec<Param>, return_type: Type, body: Vec<Stmt> },
    If { condition: Expr, then_body: Vec<Stmt>, elifs: Vec<(Expr, Vec<Stmt>)>, else_body: Vec<Stmt> },
    While { condition: Expr, body: Vec<Stmt> },
    For { variable: String, start: Expr, end: Expr, inclusive: bool, body: Vec<Stmt> },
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
    description: 'Indentation-aware lexer with INDENT/DEDENT emission and string interpolation',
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
    In,
    And,
    Or,
    Not,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    EqEq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    Colon,
    Comma,
    Arrow,
    DotDot,
    DotDotEq,
    LParen,
    RParen,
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
        "in" => Some(TokenKind::In),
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
    let mut paren_depth: usize = 0;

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

        if paren_depth == 0 {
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
                '(' => { paren_depth += 1; Some(TokenKind::LParen) }
                ')' => { paren_depth = paren_depth.saturating_sub(1); Some(TokenKind::RParen) }
                _ => None,
            };

            match single {
                Some(kind) => tokens.push(Token { kind, lexeme: ch.to_string(), line: line_no, col }),
                None => diags.push(Diagnostic::error(line_no, col, format!("unexpected character '{ch}'"))),
            }
            i += 1;
        }

        if paren_depth == 0 {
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
    description: 'Recursive-descent parser producing a typed AST for Milestone 1 grammar',
    content: `use crate::ast::{Diagnostic, Expr, ExprKind, InterpPart, Param, Program, Stmt, StmtKind, Type};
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
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek(0).kind, TokenKind::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek(0).clone();
        if !self.is_eof() {
            self.pos += 1;
        }
        tok
    }

    fn match_kind(&mut self, kind: &TokenKind) -> bool {
        if &self.peek(0).kind == kind {
            self.pos += 1;
            true
        } else {
            false
        }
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
            if let Some(s) = self.parse_stmt() {
                body.push(s);
            }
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
            TokenKind::If => self.parse_if(),
            TokenKind::While => self.parse_while(),
            TokenKind::For => self.parse_for(),
            TokenKind::Ident if matches!(self.peek(1).kind, TokenKind::Colon) => {
                let name = self.advance();
                self.advance(); // ':'
                let ty_tok = self.expect(TokenKind::Type, "expected type name after ':'")?;
                let ty = Type::from_name(&ty_tok.lexeme).unwrap_or(Type::Int64);
                self.expect(TokenKind::Eq, "expected '=' after type annotation")?;
                let value = self.parse_expr()?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt {
                    kind: StmtKind::Var { name: name.lexeme, annotation: Some(ty), value },
                    line: name.line,
                    col: name.col,
                })
            }
            TokenKind::Ident if matches!(self.peek(1).kind, TokenKind::Eq) => {
                let name = self.advance();
                self.advance(); // '='
                let value = self.parse_expr()?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt {
                    kind: StmtKind::Var { name: name.lexeme, annotation: None, value },
                    line: name.line,
                    col: name.col,
                })
            }
            _ => {
                let expr = self.parse_expr()?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt { kind: StmtKind::Expr(expr), line: tok.line, col: tok.col })
            }
        }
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
                    if let Some(t) = self.expect(TokenKind::Type, "expected parameter type") {
                        ty = Type::from_name(&t.lexeme).unwrap_or(Type::Int64);
                    }
                }
                params.push(Param { name: p.lexeme, ty });
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen, "expected ')'")?;
        let return_type = if self.match_kind(&TokenKind::Arrow) {
            let t = self.expect(TokenKind::Type, "expected return type")?;
            Type::from_name(&t.lexeme).unwrap_or(Type::Void)
        } else {
            Type::Void
        };
        self.expect(TokenKind::Colon, "expected ':' before function body")?;
        let body = self.parse_block();
        Some(Stmt {
            kind: StmtKind::Fn { name: name.lexeme, params, return_type, body },
            line: def.line,
            col: def.col,
        })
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
        Some(Stmt {
            kind: StmtKind::If { condition, then_body, elifs, else_body },
            line: kw.line,
            col: kw.col,
        })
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
        Some(Stmt {
            kind: StmtKind::For { variable: var.lexeme, start, end, inclusive, body },
            line: kw.line,
            col: kw.col,
        })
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
            if prec < min_prec {
                break;
            }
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
            return Some(Expr {
                line: op.line,
                col: op.col,
                kind: ExprKind::Unary { op: op.lexeme, operand: Box::new(operand) },
            });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Option<Expr> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Int => {
                self.advance();
                let v = tok.lexeme.parse::<i64>().unwrap_or(0);
                Some(Expr { kind: ExprKind::Int(v), line: tok.line, col: tok.col })
            }
            TokenKind::Float => {
                self.advance();
                let v = tok.lexeme.parse::<f64>().unwrap_or(0.0);
                Some(Expr { kind: ExprKind::Float(v), line: tok.line, col: tok.col })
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
                                if let Some(e) = sub.parse_expr() {
                                    parts.push(InterpPart::Expr(e));
                                }
                                self.diags.extend(sub.diags);
                            }
                            Err(e) => self.diags.extend(e),
                        },
                    }
                }
                Some(Expr { kind: ExprKind::Interp(parts), line: tok.line, col: tok.col })
            }
            TokenKind::Ident => {
                self.advance();
                if self.match_kind(&TokenKind::LParen) {
                    let mut args = Vec::new();
                    if !matches!(self.peek(0).kind, TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if !self.match_kind(&TokenKind::Comma) {
                                break;
                            }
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
    description: 'Type inference and explicit annotation validation pass',
    content: `use std::collections::HashMap;
use crate::ast::{Diagnostic, Expr, ExprKind, InterpPart, Program, Stmt, StmtKind, Type};

struct FnSig {
    params: Vec<Type>,
    return_type: Type,
}

fn is_assignable(target: Type, value: Type) -> bool {
    if target == value { return true; }
    if target.is_int() && value.is_int() { return true; }
    if target == Type::Float64 && (value.is_float() || value.is_int()) { return true; }
    if target == Type::Float32 && (value == Type::Float32 || value.is_int()) { return true; }
    false
}

fn promote(a: Type, b: Type) -> Type {
    if a == Type::Float64 || b == Type::Float64 { return Type::Float64; }
    if a == Type::Float32 || b == Type::Float32 { return Type::Float32; }
    if a == Type::Int64 || b == Type::Int64 { return Type::Int64; }
    Type::Int32
}

struct Checker {
    fns: HashMap<String, FnSig>,
    scopes: Vec<HashMap<String, Type>>,
    current_ret: Type,
    in_fn: bool,
    diags: Vec<Diagnostic>,
}

impl Checker {
    fn lookup(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(*t);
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
                    if let InterpPart::Expr(e) = part {
                        self.check_expr(e);
                    }
                }
                Type::Str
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
                    _ if lt.is_numeric() && rt.is_numeric() => promote(lt, rt),
                    _ => {
                        self.diags.push(Diagnostic::error(
                            expr.line,
                            expr.col,
                            format!("operator '{op}' does not support {} and {}", lt.display_name(), rt.display_name()),
                        ));
                        Type::Int64
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                let sig = self.fns.get(callee).map(|s| (s.params.clone(), s.return_type));
                match sig {
                    Some((params, ret)) => {
                        if params.len() != args.len() {
                            self.diags.push(Diagnostic::error(
                                expr.line,
                                expr.col,
                                format!("function '{callee}' expects {} argument(s), got {}", params.len(), args.len()),
                            ));
                        }
                        for (arg, expected) in args.iter().zip(params.iter()) {
                            let got = self.check_expr(arg);
                            if !is_assignable(*expected, got) {
                                self.diags.push(Diagnostic::error(
                                    arg.line,
                                    arg.col,
                                    format!("argument mismatch: expected {}, got {}", expected.display_name(), got.display_name()),
                                ));
                            }
                        }
                        ret
                    }
                    None => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("unknown function '{callee}'")));
                        Type::Int64
                    }
                }
            }
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Var { name, annotation, value } => {
                let got = self.check_expr(value);
                if let Some(target) = annotation {
                    if !is_assignable(*target, got) {
                        self.diags.push(Diagnostic::error(
                            stmt.line,
                            stmt.col,
                            format!("cannot assign {} to '{name}' declared as {}", got.display_name(), target.display_name()),
                        ));
                    }
                    self.scopes.last_mut().unwrap().insert(name.clone(), *target);
                } else if let Some(existing) = self.lookup(name) {
                    if !is_assignable(existing, got) {
                        self.diags.push(Diagnostic::error(
                            stmt.line,
                            stmt.col,
                            format!("cannot reassign '{name}' ({}) with {}", existing.display_name(), got.display_name()),
                        ));
                    }
                } else {
                    self.scopes.last_mut().unwrap().insert(name.clone(), got);
                }
            }
            StmtKind::Say(e) | StmtKind::Expr(e) => { self.check_expr(e); }
            StmtKind::Return(opt) => match opt {
                None if self.current_ret != Type::Void => {
                    self.diags.push(Diagnostic::error(stmt.line, stmt.col, "missing return value"));
                }
                Some(e) if self.in_fn => {
                    let got = self.check_expr(e);
                    if !is_assignable(self.current_ret, got) {
                        self.diags.push(Diagnostic::error(
                            stmt.line,
                            stmt.col,
                            format!("return mismatch: expected {}, got {}", self.current_ret.display_name(), got.display_name()),
                        ));
                    }
                }
                _ => {}
            },
            StmtKind::Fn { params, return_type, body, .. } => {
                let prev_ret = self.current_ret;
                let prev_fn = self.in_fn;
                self.current_ret = *return_type;
                self.in_fn = true;
                let mut scope = HashMap::new();
                for p in params {
                    scope.insert(p.name.clone(), p.ty);
                }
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
        scopes: vec![HashMap::new()],
        current_ret: Type::Void,
        in_fn: false,
        diags: Vec::new(),
    };

    for stmt in &program.statements {
        if let StmtKind::Fn { name, params, return_type, .. } = &stmt.kind {
            checker.fns.insert(
                name.clone(),
                FnSig { params: params.iter().map(|p| p.ty).collect(), return_type: *return_type },
            );
        }
    }

    for stmt in &program.statements {
        checker.check_stmt(stmt);
    }

    if checker.diags.is_empty() { Ok(()) } else { Err(checker.diags) }
}
`,
  },
  {
    path: 'src/codegen.rs',
    language: 'rust',
    description: 'Direct modern LLVM IR (.ll) text emitter using opaque pointers (ptr)',
    content: `use std::collections::HashMap;
use std::fmt::Write;
use crate::ast::{Expr, ExprKind, InterpPart, Program, Stmt, StmtKind, Type};

struct Slot {
    ptr: String,
    ty: Type,
}

struct Emitter {
    globals: Vec<String>,
    functions: Vec<String>,
    body: Vec<String>,
    scopes: Vec<HashMap<String, Slot>>,
    fn_sigs: HashMap<String, (Vec<Type>, Type)>,
    str_id: usize,
    reg_id: usize,
    lbl_id: usize,
    terminated: bool,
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
                return Some((slot.ptr.clone(), slot.ty));
            }
        }
        None
    }

    fn coerce(&mut self, reg: String, from: Type, to: Type) -> String {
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
                    if ty.is_float() {
                        self.body.push(format!("  {r} = fneg {} {v}", ty.llvm_name()));
                    } else {
                        self.body.push(format!("  {r} = sub {} 0, {v}", ty.llvm_name()));
                    }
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
                let ty = if lt == Type::Float64 || rt == Type::Float64 {
                    Type::Float64
                } else if lt == Type::Float32 || rt == Type::Float32 {
                    Type::Float32
                } else if lt == Type::Int32 && rt == Type::Int32 {
                    Type::Int32
                } else {
                    Type::Int64
                };
                let lv = self.coerce(lr, lt, ty);
                let rv = self.coerce(rr, rt, ty);
                let r = self.next_reg();
                let is_cmp = matches!(op.as_str(), "==" | "!=" | "<" | "<=" | ">" | ">=");
                if is_cmp {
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
                    (true, "+") => "fadd", (true, "-") => "fsub", (true, "*") => "fmul",
                    (true, "/") => "fdiv", (true, "%") => "frem",
                    (false, "+") => "add", (false, "-") => "sub", (false, "*") => "mul",
                    (false, "/") => "sdiv", _ => "srem",
                };
                self.body.push(format!("  {r} = {instr} {} {lv}, {rv}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Call { callee, args } => {
                let (params, ret) = self.fn_sigs.get(callee).cloned().unwrap_or((vec![], Type::Void));
                let mut rendered = Vec::new();
                for (i, arg) in args.iter().enumerate() {
                    let (v, ty) = self.emit_expr(arg);
                    let target = params.get(i).copied().unwrap_or(ty);
                    let coerced = self.coerce(v, ty, target);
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
                        self.push_printf_arg(&mut fmt, &mut args, reg, ty);
                    }
                }
            }
        } else {
            let (reg, ty) = self.emit_expr(expr);
            self.push_printf_arg(&mut fmt, &mut args, reg, ty);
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

    fn push_printf_arg(&mut self, fmt: &mut String, args: &mut Vec<String>, reg: String, ty: Type) {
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
            Type::Void => {}
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt) {
        if self.terminated { return; }
        match &stmt.kind {
            StmtKind::Var { name, annotation, value } => {
                let (v, vt) = self.emit_expr(value);
                if annotation.is_none() {
                    if let Some((ptr, existing_ty)) = self.lookup(name) {
                        let cv = self.coerce(v, vt, existing_ty);
                        self.body.push(format!("  store {} {cv}, ptr {ptr}", existing_ty.llvm_name()));
                        return;
                    }
                }
                let ty = annotation.unwrap_or(vt);
                let cv = self.coerce(v, vt, ty);
                let ptr = self.next_reg();
                self.body.push(format!("  {ptr} = alloca {}", ty.llvm_name()));
                self.body.push(format!("  store {} {cv}, ptr {ptr}", ty.llvm_name()));
                self.scopes.last_mut().unwrap().insert(name.clone(), Slot { ptr, ty });
            }
            StmtKind::Say(e) => self.emit_say(e),
            StmtKind::Return(opt) => {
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
                    let next_lbl = if i + 1 == branches.len() && else_body.is_empty() {
                        end_lbl.clone()
                    } else {
                        self.next_lbl("if.next")
                    };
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
                let sc = self.coerce(sv, st, Type::Int64);
                let ec = self.coerce(ev, et, Type::Int64);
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
            StmtKind::Fn { .. } => {}
        }
    }
}

pub fn emit_llvm_ir(program: &Program) -> String {
    let mut em = Emitter {
        globals: Vec::new(),
        functions: Vec::new(),
        body: Vec::new(),
        scopes: Vec::new(),
        fn_sigs: HashMap::new(),
        str_id: 0,
        reg_id: 0,
        lbl_id: 0,
        terminated: false,
    };

    for stmt in &program.statements {
        if let StmtKind::Fn { name, params, return_type, .. } = &stmt.kind {
            em.fn_sigs.insert(name.clone(), (params.iter().map(|p| p.ty).collect(), *return_type));
        }
    }

    for stmt in &program.statements {
        if let StmtKind::Fn { name, params, return_type, body } = &stmt.kind {
            em.body.clear();
            em.reg_id = 0;
            em.lbl_id = 0;
            em.terminated = false;
            em.scopes = vec![HashMap::new()];
            let sig = params.iter().map(|p| format!("{} %{}.arg", p.ty.llvm_name(), p.name)).collect::<Vec<_>>().join(", ");
            for p in params {
                let slot = em.next_reg();
                em.body.push(format!("  {slot} = alloca {}", p.ty.llvm_name()));
                em.body.push(format!("  store {} %{}.arg, ptr {slot}", p.ty.llvm_name(), p.name));
                em.scopes[0].insert(p.name.clone(), Slot { ptr: slot, ty: p.ty });
            }
            for s in body { em.emit_stmt(s); }
            if !em.terminated {
                em.body.push(match return_type {
                    Type::Void => "  ret void".to_string(),
                    Type::Float32 | Type::Float64 => format!("  ret {} 0.0", return_type.llvm_name()),
                    Type::Str => "  ret ptr null".to_string(),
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
    for stmt in &program.statements {
        if !matches!(stmt.kind, StmtKind::Fn { .. }) {
            em.emit_stmt(stmt);
        }
    }
    if !em.terminated { em.body.push("  ret i32 0".to_string()); }

    let mut out = String::new();
    let _ = writeln!(out, "; ModuleID = \\"i_lang_module\\"");
    let _ = writeln!(out, "; Generated by I v0.1 compiler (opaque pointers enabled)");
    let _ = writeln!(out, "; Compile with: clang -O3 output.ll -o program");
    let _ = writeln!(out);
    let _ = writeln!(out, "declare i32 @printf(ptr nocapture readonly, ...)");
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
    description: 'Safe clang -O3 invocation and diagnostic printer with line highlights',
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
    description: 'Hello World example demonstrating interpolation, types, and functions',
    content: `# Welcome to I v0.1
name = "Alex"
score: int32 = 42

define greet(person: str, pts: int32):
    say "Hello, {person}! Current score: {pts}"

greet(name, score)
`,
  },
  {
    path: 'examples/math.i',
    language: 'i',
    description: 'Typed numeric arithmetic example',
    content: `total: int64 = 0
rate: float64 = 1.5

define compute_pay(hours: int64, hourly: float64) -> float64:
    return hours * hourly

pay = compute_pay(40, rate * 30.0)
total = 1000
say "Pay: {pay}, Total: {total}"
`,
  },
  {
    path: 'examples/fib.i',
    language: 'i',
    description: 'Recursive Fibonacci sequence compiled to native SSA calls',
    content: `define fib(n: int64) -> int64:
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)

for i in 0..=10:
    val = fib(i)
    say "fib({i}) = {val}"
`,
  },
];
