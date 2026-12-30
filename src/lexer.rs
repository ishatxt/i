use crate::error::Diagnostic;
use crate::token::{InterpPartToken, Span, Token, TokenKind};

fn lookup_keyword(word: &str) -> Option<TokenKind> {
    match word {
        "say" => Some(TokenKind::Say),
        "ask" => Some(TokenKind::Ask),
        "to" => Some(TokenKind::To),
        "give" => Some(TokenKind::Give),
        "if" => Some(TokenKind::If),
        "else" => Some(TokenKind::Else),
        "repeat" => Some(TokenKind::Repeat),
        "times" => Some(TokenKind::Times),
        "from" => Some(TokenKind::From),
        "in" => Some(TokenKind::In),
        "while" => Some(TokenKind::While),
        "break" => Some(TokenKind::Break),
        "continue" => Some(TokenKind::Continue),
        "group" => Some(TokenKind::Group),
        "memory" => Some(TokenKind::Memory),
        "bytes" => Some(TokenKind::Bytes),
        "as" => Some(TokenKind::As),
        "use" => Some(TokenKind::Use),
        "link" => Some(TokenKind::Link),
        "external" => Some(TokenKind::External),
        "ptr" => Some(TokenKind::Ptr),
        "of" => Some(TokenKind::Of),
        "address" => Some(TokenKind::Address),
        "value" => Some(TokenKind::Value),
        "at" => Some(TokenKind::At),
        "null" => Some(TokenKind::Null),
        "const" => Some(TokenKind::Const),
        "and" => Some(TokenKind::And),
        "or" => Some(TokenKind::Or),
        "not" => Some(TokenKind::Not),
        "true" => Some(TokenKind::True),
        "false" => Some(TokenKind::False),
        "sizeof" => Some(TokenKind::Sizeof),
        "needs" => Some(TokenKind::Needs),
        "can" => Some(TokenKind::Can),
        "fail" => Some(TokenKind::Fail),
        "try" => Some(TokenKind::Try),
        "move" => Some(TokenKind::Move),
        "test" => Some(TokenKind::Test),
        "fuzz" => Some(TokenKind::Fuzz),
        "with" => Some(TokenKind::With),
        "expect" => Some(TokenKind::Expect),
        "parallel" => Some(TokenKind::Parallel),
        "task" => Some(TokenKind::Task),
        "choice" => Some(TokenKind::Choice),
        "match" => Some(TokenKind::Match),
        "require" => Some(TokenKind::Require),
        "ensure" => Some(TokenKind::Ensure),
        "int8" | "int16" | "int32" | "int64" | "uint8" | "uint32" | "uint64" | "float32"
        | "float64" | "bool" | "str" | "void" => Some(TokenKind::TypeName(word.to_string())),
        _ => None,
    }
}

fn parse_escape(ch: char) -> Result<char, String> {
    match ch {
        'n' => Ok('\n'),
        'r' => Ok('\r'),
        't' => Ok('\t'),
        '\\' => Ok('\\'),
        '"' => Ok('"'),
        '{' => Ok('{'),
        '}' => Ok('}'),
        '0' => Ok('\0'),
        other => Err(format!("unknown escape sequence '\\{other}'")),
    }
}

fn scan_string_parts(raw: &str, base_col: usize) -> Result<(bool, Vec<InterpPartToken>), (String, usize)> {
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    let mut text = String::new();
    let mut parts: Vec<InterpPartToken> = Vec::new();
    let mut has_interp = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' {
            if i + 1 >= chars.len() {
                return Err(("trailing backslash in string literal".to_string(), base_col + i + 1));
            }
            match parse_escape(chars[i + 1]) {
                Ok(esc) => text.push(esc),
                Err(msg) => return Err((msg, base_col + i + 1)),
            }
            i += 2;
            continue;
        }
        if ch == '{' {
            has_interp = true;
            if !text.is_empty() {
                parts.push(InterpPartToken::Text(std::mem::take(&mut text)));
            }
            let expr_start = i + 1;
            let mut j = expr_start;
            let mut depth = 1usize;
            let mut in_nested_str = false;
            while j < chars.len() && depth > 0 {
                let c = chars[j];
                if in_nested_str {
                    if c == '\\' && j + 1 < chars.len() {
                        j += 2;
                        continue;
                    }
                    if c == '"' {
                        in_nested_str = false;
                    }
                } else {
                    match c {
                        '"' => in_nested_str = true,
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                j += 1;
            }
            if depth != 0 {
                return Err((
                    "unclosed '{' inside interpolated string".to_string(),
                    base_col + i + 1,
                ));
            }
            let code: String = chars[expr_start..j - 1].iter().collect();
            if code.trim().is_empty() {
                return Err((
                    "empty interpolation '{}' inside string".to_string(),
                    base_col + i + 1,
                ));
            }
            parts.push(InterpPartToken::ExprSource {
                code,
                col_offset: base_col + expr_start + 1,
            });
            i = j;
            continue;
        }
        text.push(ch);
        i += 1;
    }

    if !text.is_empty() {
        parts.push(InterpPartToken::Text(text));
    }

    Ok((has_interp, parts))
}

fn parse_int_digits(digits: &str, radix: u32, span: &Span, diags: &mut Vec<Diagnostic>) -> i64 {
    let cleaned: String = digits.chars().filter(|c| *c != '_').collect();
    if cleaned.is_empty() {
        diags.push(
            Diagnostic::error(span.clone(), "number literal has no digits")
                .with_hint("Provide at least one digit after 0x or 0b (for example: 0xFF or 0b1010)."),
        );
        return 0;
    }
    match i64::from_str_radix(&cleaned, radix) {
        Ok(v) => v,
        Err(_) => {
            // Allow unsigned 64-bit bit patterns for hex/binary literals (e.g., 0xFFFFFFFFFFFFFFFF).
            match u64::from_str_radix(&cleaned, radix) {
                Ok(u) if radix != 10 => u as i64,
                _ => {
                    diags.push(
                        Diagnostic::error(span.clone(), format!("integer literal '{digits}' is out of range for int64"))
                            .with_hint("Use a value that fits within signed 64-bit range."),
                    );
                    0
                }
            }
        }
    }
}

pub fn tokenize(file: &str, source: &str) -> Result<Vec<Token>, Vec<Diagnostic>> {
    tokenize_with_offset(file, source, 1, 0, true)
}

pub fn tokenize_fragment(file: &str, source: &str, line: usize, col_offset: usize) -> Result<Vec<Token>, Vec<Diagnostic>> {
    tokenize_with_offset(file, source, line, col_offset, false)
}

fn tokenize_with_offset(
    file: &str,
    source: &str,
    start_line: usize,
    col_offset: usize,
    track_indent: bool,
) -> Result<Vec<Token>, Vec<Diagnostic>> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut diags: Vec<Diagnostic> = Vec::new();
    let mut indent_stack: Vec<usize> = vec![0];
    let mut delim_depth: usize = 0;

    let raw_lines: Vec<&str> = source.split('\n').collect();
    let mut last_line = start_line;

    for (line_idx, raw_line) in raw_lines.iter().enumerate() {
        let line_no = start_line + line_idx;
        last_line = line_no;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let chars: Vec<char> = line.chars().collect();

        // Measure leading indentation and detect mixed tabs/spaces.
        let mut indent = 0usize;
        let mut seen_tab = false;
        let mut seen_space = false;
        while indent < chars.len() && (chars[indent] == ' ' || chars[indent] == '\t') {
            if chars[indent] == '\t' {
                seen_tab = true;
            } else {
                seen_space = true;
            }
            indent += 1;
        }

        // Skip blank lines and comment-only lines for indentation tracking.
        if indent >= chars.len() || chars[indent] == '#' {
            continue;
        }

        if track_indent && seen_tab && seen_space {
            diags.push(
                Diagnostic::error(
                    Span::new(file, line_no, 1, indent.max(1)),
                    "mixed tabs and spaces in indentation",
                )
                .with_hint("Use spaces only (4 spaces per indent level) on every line."),
            );
            continue;
        }

        if track_indent && delim_depth == 0 {
            let current = *indent_stack.last().unwrap_or(&0);
            if indent > current {
                indent_stack.push(indent);
                tokens.push(Token {
                    kind: TokenKind::Indent,
                    lexeme: String::new(),
                    span: Span::new(file, line_no, 1, indent.max(1)),
                });
            } else if indent < current {
                while indent_stack.len() > 1 && indent < *indent_stack.last().unwrap_or(&0) {
                    indent_stack.pop();
                    tokens.push(Token {
                        kind: TokenKind::Dedent,
                        lexeme: String::new(),
                        span: Span::new(file, line_no, 1, 1),
                    });
                }
                let matched = *indent_stack.last().unwrap_or(&0);
                if indent != matched {
                    diags.push(
                        Diagnostic::error(
                            Span::new(file, line_no, 1, indent.max(1)),
                            format!("inconsistent indentation ({indent} spaces, expected {matched})"),
                        )
                        .with_hint("Align this line with an outer block using a multiple of 4 spaces."),
                    );
                }
            }
        }

        let mut i = indent;
        while i < chars.len() {
            let ch = chars[i];
            let col = col_offset + i + 1;

            if ch == ' ' || ch == '\t' {
                i += 1;
                continue;
            }
            if ch == '#' {
                break;
            }

            // Numbers: decimal, underscore separators, 0x hex, 0b binary, floats
            if ch.is_ascii_digit() {
                if ch == '0' && i + 1 < chars.len() && (chars[i + 1] == 'x' || chars[i + 1] == 'X') {
                    let mut end = i + 2;
                    while end < chars.len() && (chars[end].is_ascii_hexdigit() || chars[end] == '_') {
                        end += 1;
                    }
                    let lexeme: String = chars[i..end].iter().collect();
                    let digits: String = chars[i + 2..end].iter().collect();
                    let span = Span::new(file, line_no, col, end - i);
                    let val = parse_int_digits(&digits, 16, &span, &mut diags);
                    tokens.push(Token { kind: TokenKind::Int(val), lexeme, span });
                    i = end;
                    continue;
                }
                if ch == '0' && i + 1 < chars.len() && (chars[i + 1] == 'b' || chars[i + 1] == 'B') {
                    let mut end = i + 2;
                    while end < chars.len() && (chars[end] == '0' || chars[end] == '1' || chars[end] == '_') {
                        end += 1;
                    }
                    let lexeme: String = chars[i..end].iter().collect();
                    let digits: String = chars[i + 2..end].iter().collect();
                    let span = Span::new(file, line_no, col, end - i);
                    let val = parse_int_digits(&digits, 2, &span, &mut diags);
                    tokens.push(Token { kind: TokenKind::Int(val), lexeme, span });
                    i = end;
                    continue;
                }
                let mut end = i;
                while end < chars.len() && (chars[end].is_ascii_digit() || chars[end] == '_') {
                    end += 1;
                }
                let mut is_float = false;
                if end + 1 < chars.len() && chars[end] == '.' && chars[end + 1].is_ascii_digit() {
                    is_float = true;
                    end += 1;
                    while end < chars.len() && (chars[end].is_ascii_digit() || chars[end] == '_') {
                        end += 1;
                    }
                }
                let lexeme: String = chars[i..end].iter().collect();
                let span = Span::new(file, line_no, col, end - i);
                if is_float {
                    let cleaned: String = lexeme.chars().filter(|c| *c != '_').collect();
                    let val = match cleaned.parse::<f64>() {
                        Ok(f) => f,
                        Err(_) => {
                            diags.push(Diagnostic::error(
                                span.clone(),
                                format!("invalid floating-point number '{lexeme}'"),
                            ));
                            0.0
                        }
                    };
                    tokens.push(Token { kind: TokenKind::Float(val), lexeme, span });
                } else {
                    let val = parse_int_digits(&lexeme, 10, &span, &mut diags);
                    tokens.push(Token { kind: TokenKind::Int(val), lexeme, span });
                }
                i = end;
                continue;
            }

            // Strings & interpolation
            if ch == '"' {
                let mut end = i + 1;
                let mut closed = false;
                let mut interp_depth = 0usize;
                let mut in_nested_str = false;
                while end < chars.len() {
                    let c = chars[end];
                    if c == '\\' && end + 1 < chars.len() {
                        end += 2;
                        continue;
                    }
                    if interp_depth == 0 {
                        if c == '{' {
                            interp_depth = 1;
                        } else if c == '"' {
                            closed = true;
                            break;
                        }
                    } else if in_nested_str {
                        if c == '"' {
                            in_nested_str = false;
                        }
                    } else {
                        match c {
                            '"' => in_nested_str = true,
                            '{' => interp_depth += 1,
                            '}' => interp_depth -= 1,
                            _ => {}
                        }
                    }
                    end += 1;
                }
                if !closed {
                    diags.push(
                        Diagnostic::error(
                            Span::new(file, line_no, col, (chars.len() - i).max(1)),
                            "unterminated string literal",
                        )
                        .with_hint("Close this string with a matching double quote '\"'."),
                    );
                    break;
                }
                let raw_inner: String = chars[i + 1..end].iter().collect();
                let full_len = end - i + 1;
                let span = Span::new(file, line_no, col, full_len);
                match scan_string_parts(&raw_inner, col) {
                    Ok((true, parts)) => {
                        tokens.push(Token {
                            kind: TokenKind::InterpStr(parts),
                            lexeme: raw_inner,
                            span,
                        });
                    }
                    Ok((false, parts)) => {
                        let mut text = String::new();
                        for p in parts {
                            if let InterpPartToken::Text(t) = p {
                                text.push_str(&t);
                            }
                        }
                        tokens.push(Token {
                            kind: TokenKind::Str(text),
                            lexeme: raw_inner,
                            span,
                        });
                    }
                    Err((msg, err_col)) => {
                        diags.push(Diagnostic::error(
                            Span::new(file, line_no, err_col, 1),
                            msg,
                        ));
                    }
                }
                i = end + 1;
                continue;
            }

            // Identifiers & keywords
            if ch.is_ascii_alphabetic() || ch == '_' {
                let mut end = i;
                while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                let word: String = chars[i..end].iter().collect();
                let span = Span::new(file, line_no, col, end - i);
                let kind = lookup_keyword(&word).unwrap_or_else(|| TokenKind::Ident(word.clone()));
                tokens.push(Token { kind, lexeme: word, span });
                i = end;
                continue;
            }

            // Two-character operators
            if i + 1 < chars.len() {
                let two = [ch, chars[i + 1]];
                let two_kind = match two {
                    ['-', '>'] => Some((TokenKind::Arrow, "->")),
                    ['=', '='] => Some((TokenKind::EqEq, "==")),
                    ['!', '='] => Some((TokenKind::Neq, "!=")),
                    ['<', '='] => Some((TokenKind::Lte, "<=")),
                    ['>', '='] => Some((TokenKind::Gte, ">=")),
                    ['+', '='] => Some((TokenKind::PlusEq, "+=")),
                    ['-', '='] => Some((TokenKind::MinusEq, "-=")),
                    ['*', '='] => Some((TokenKind::StarEq, "*=")),
                    ['/', '='] => Some((TokenKind::SlashEq, "/=")),
                    _ => None,
                };
                if let Some((kind, lex)) = two_kind {
                    tokens.push(Token {
                        kind,
                        lexeme: lex.to_string(),
                        span: Span::new(file, line_no, col, 2),
                    });
                    i += 2;
                    continue;
                }
            }

            // Single-character operators and punctuation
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
                '@' => Some(TokenKind::AtSign),
                '(' => {
                    delim_depth += 1;
                    Some(TokenKind::LParen)
                }
                ')' => {
                    delim_depth = delim_depth.saturating_sub(1);
                    Some(TokenKind::RParen)
                }
                '[' => {
                    delim_depth += 1;
                    Some(TokenKind::LBracket)
                }
                ']' => {
                    delim_depth = delim_depth.saturating_sub(1);
                    Some(TokenKind::RBracket)
                }
                _ => None,
            };

            match single {
                Some(kind) => {
                    tokens.push(Token {
                        kind,
                        lexeme: ch.to_string(),
                        span: Span::new(file, line_no, col, 1),
                    });
                }
                None => {
                    let hint = match ch {
                        ';' => "I does not use semicolons — just put each statement on its own line.",
                        '{' | '}' => "I uses indentation and ':' instead of curly braces.",
                        '&' => "Use 'address of <var>' instead of '&'.",
                        _ => "Remove or replace this unrecognized symbol.",
                    };
                    diags.push(
                        Diagnostic::error(
                            Span::new(file, line_no, col, 1),
                            format!("unexpected character '{ch}'"),
                        )
                        .with_hint(hint),
                    );
                }
            }
            i += 1;
        }

        if track_indent && delim_depth == 0 {
            tokens.push(Token {
                kind: TokenKind::Newline,
                lexeme: "\n".to_string(),
                span: Span::new(file, line_no, col_offset + chars.len() + 1, 1),
            });
        }
    }

    if track_indent {
        while indent_stack.len() > 1 {
            indent_stack.pop();
            tokens.push(Token {
                kind: TokenKind::Dedent,
                lexeme: String::new(),
                span: Span::new(file, last_line, 1, 1),
            });
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        lexeme: String::new(),
        span: Span::new(file, last_line, 1, 1),
    });

    if diags.is_empty() {
        Ok(tokens)
    } else {
        Err(diags)
    }
}
