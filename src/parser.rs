use crate::ast::{AssignTarget, Diagnostic, Expr, ExprKind, GroupField, InterpPart, NamedArg, Param, Program, Stmt, StmtKind, Type};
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
            TokenKind::Type if tok.lexeme == "ptr" => {
                self.advance();
                if self.match_kind(&TokenKind::Of) {
                    let inner = self.parse_type()?;
                    Some(Type::Ptr(Box::new(inner)))
                } else {
                    Some(Type::RawPtr)
                }
            }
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
            TokenKind::Use => {
                self.advance();
                let path_tok = self.expect(TokenKind::Str, "expected file path string after 'use'")?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt { kind: StmtKind::Use(path_tok.lexeme), line: tok.line, col: tok.col })
            }
            TokenKind::Link => {
                self.advance();
                let lib_tok = self.expect(TokenKind::Str, "expected library name string after 'link'")?;
                self.match_kind(&TokenKind::Newline);
                Some(Stmt { kind: StmtKind::Link(lib_tok.lexeme), line: tok.line, col: tok.col })
            }
            TokenKind::External => self.parse_external(),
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
                        ExprKind::ValueAt(ptr_expr) => Some(Stmt {
                            kind: StmtKind::Assign { target: AssignTarget::ValueAt(*ptr_expr), op: op.to_string(), value },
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

    fn parse_params(&mut self) -> Option<Vec<Param>> {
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
        Some(params)
    }

    fn parse_external(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        self.expect(TokenKind::To, "expected 'to' after 'external'")?;
        let name = self.expect(TokenKind::Ident, "expected external function name")?;
        let params = self.parse_params()?;
        let return_type = if self.match_kind(&TokenKind::Arrow) {
            self.parse_type().unwrap_or(Type::Void)
        } else {
            Type::Void
        };
        self.match_kind(&TokenKind::Newline);
        Some(Stmt { kind: StmtKind::External { name: name.lexeme, params, return_type }, line: kw.line, col: kw.col })
    }

    fn parse_fn(&mut self) -> Option<Stmt> {
        let def = self.advance();
        let name = self.expect(TokenKind::Ident, "expected function name")?;
        let params = self.parse_params()?;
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
            TokenKind::Null => {
                self.advance();
                Some(Expr { kind: ExprKind::Null, line: tok.line, col: tok.col })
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
            TokenKind::Ask => {
                self.advance();
                let prompt = self.parse_expr()?;
                Some(Expr { kind: ExprKind::Ask(Box::new(prompt)), line: tok.line, col: tok.col })
            }
            TokenKind::Address => {
                self.advance();
                self.expect(TokenKind::Of, "expected 'of' after 'address'")?;
                let target = self.parse_postfix()?;
                Some(Expr { kind: ExprKind::AddressOf(Box::new(target)), line: tok.line, col: tok.col })
            }
            TokenKind::Value => {
                self.advance();
                self.expect(TokenKind::At, "expected 'at' after 'value'")?;
                let ptr_expr = self.parse_postfix()?;
                Some(Expr { kind: ExprKind::ValueAt(Box::new(ptr_expr)), line: tok.line, col: tok.col })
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
