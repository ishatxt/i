use crate::ast::Diagnostic;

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
    Ask,
    Use,
    Link,
    External,
    To,
    Of,
    Address,
    Value,
    At,
    Null,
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
        "ask" => Some(TokenKind::Ask),
        "use" => Some(TokenKind::Use),
        "link" => Some(TokenKind::Link),
        "external" => Some(TokenKind::External),
        "to" => Some(TokenKind::To),
        "of" => Some(TokenKind::Of),
        "address" => Some(TokenKind::Address),
        "value" => Some(TokenKind::Value),
        "at" => Some(TokenKind::At),
        "null" => Some(TokenKind::Null),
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
        "int32" | "int64" | "float32" | "float64" | "bool" | "str" | "ptr" | "void" => Some(TokenKind::Type),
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
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => buf.push('\n'),
                't' => buf.push('\t'),
                '"' => buf.push('"'),
                '\\' => buf.push('\\'),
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

        while start < bytes.len() && (bytes[start] == b' ' || bytes[start] == b'\t') {
            indent += if bytes[start] == b'\t' { 4 } else { 1 };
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

            if ch == ' ' || ch == '\t' {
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
                    if chars[end] == '\\' && end + 1 < chars.len() {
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
            tokens.push(Token { kind: TokenKind::Newline, lexeme: "\n".into(), line: line_no, col: line.len() + 1 });
        }
    }

    while indent_stack.len() > 1 {
        indent_stack.pop();
        tokens.push(Token { kind: TokenKind::Dedent, lexeme: String::new(), line: lines.len().max(1), col: 1 });
    }
    tokens.push(Token { kind: TokenKind::Eof, lexeme: String::new(), line: lines.len().max(1), col: 1 });

    if diags.is_empty() { Ok(tokens) } else { Err(diags) }
}
