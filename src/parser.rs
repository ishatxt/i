use crate::ast::{
    AssignOp, AssignTarget, BinaryOp, ChoiceVariant, DeriveTrait, Effect, Expr, ExprKind,
    FuzzParam, GroupField, InterpPart, MatchArm, MatchPattern, MockKind, NamedArg, Param, Program,
    RepeatKind, Stmt, StmtKind, TaskStmt, Type, UnaryOp,
};
use crate::error::Diagnostic;
use crate::lexer;
use crate::token::{InterpPartToken, Span, Token, TokenKind};

pub struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    eof_token: Token,
    pub diags: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        let eof_token = tokens.last().cloned().unwrap_or(Token {
            kind: TokenKind::Eof,
            lexeme: String::new(),
            span: Span::synthetic(),
        });
        Self {
            tokens,
            pos: 0,
            eof_token,
            diags: Vec::new(),
        }
    }

    fn peek(&self, offset: usize) -> &Token {
        self.tokens.get(self.pos + offset).unwrap_or(&self.eof_token)
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek(0).kind, TokenKind::Eof)
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(0).kind, TokenKind::Newline) {
            self.pos += 1;
        }
    }

    fn expect_colon(&mut self) -> bool {
        if matches!(self.peek(0).kind, TokenKind::Colon) {
            self.pos += 1;
            true
        } else {
            let tok = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(
                    tok.span.clone(),
                    format!("expected ':' (got {})", tok.kind.describe()),
                )
                .with_hint("Add ':' at the end of the line before starting an indented block."),
            );
            false
        }
    }

    fn expect_newline_or_eof(&mut self) {
        if matches!(self.peek(0).kind, TokenKind::Newline) {
            self.pos += 1;
        } else if !matches!(self.peek(0).kind, TokenKind::Eof | TokenKind::Dedent) {
            let tok = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(
                    tok.span.clone(),
                    format!("unexpected token {} at end of line", tok.kind.describe()),
                )
                .with_hint("Put each statement on its own line (no semicolons needed)."),
            );
            self.sync_line();
        }
    }

    fn expect_ident(&mut self, what: &str) -> Option<(String, Span)> {
        let tok = self.peek(0).clone();
        if let TokenKind::Ident(name) = tok.kind {
            self.pos += 1;
            Some((name, tok.span))
        } else {
            self.diags.push(Diagnostic::error(
                tok.span.clone(),
                format!("expected {what} (got {})", tok.kind.describe()),
            ));
            None
        }
    }

    fn expect_str(&mut self, what: &str) -> Option<(String, Span)> {
        let tok = self.peek(0).clone();
        if let TokenKind::Str(s) = tok.kind {
            self.pos += 1;
            Some((s, tok.span))
        } else {
            self.diags.push(
                Diagnostic::error(
                    tok.span.clone(),
                    format!("expected string literal for {what} (got {})", tok.kind.describe()),
                )
                .with_hint("Wrap the name or path in double quotes, for example: \"math_utils.i\"."),
            );
            None
        }
    }

    fn sync_line(&mut self) {
        while !self.is_eof()
            && !matches!(self.peek(0).kind, TokenKind::Newline | TokenKind::Dedent)
        {
            self.pos += 1;
        }
        if matches!(self.peek(0).kind, TokenKind::Newline) {
            self.pos += 1;
        }
    }

    fn parse_block(&mut self) -> Vec<Stmt> {
        if matches!(self.peek(0).kind, TokenKind::Newline) {
            self.pos += 1;
        } else if !self.is_eof() {
            let tok = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(tok.span.clone(), "expected a new line before the indented block")
                    .with_hint("Put the block body on the next line indented by 4 spaces."),
            );
            self.sync_line();
        }
        self.skip_newlines();
        if !matches!(self.peek(0).kind, TokenKind::Indent) {
            let tok = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(tok.span.clone(), "expected an indented block")
                    .with_hint("Indent the lines inside this block by 4 spaces."),
            );
            return Vec::new();
        }
        self.pos += 1; // consume Indent

        let mut body = Vec::new();
        self.skip_newlines();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Dedent) {
            let before = self.pos;
            if let Some(stmt) = self.parse_stmt() {
                body.push(stmt);
            } else {
                self.sync_line();
            }
            if self.pos == before
                && !self.is_eof()
                && !matches!(self.peek(0).kind, TokenKind::Dedent)
            {
                self.pos += 1;
            }
            self.skip_newlines();
        }
        if matches!(self.peek(0).kind, TokenKind::Dedent) {
            self.pos += 1;
        }
        body
    }

    fn parse_type(&mut self) -> Option<Type> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Ptr => {
                self.pos += 1;
                if matches!(self.peek(0).kind, TokenKind::Of) {
                    self.pos += 1;
                    let inner = self.parse_type()?;
                    Some(Type::Ptr(Box::new(inner)))
                } else {
                    Some(Type::RawPtr)
                }
            }
            TokenKind::TypeName(name) => {
                self.pos += 1;
                Type::from_name(&name)
            }
            TokenKind::Ident(name) => {
                self.pos += 1;
                if name == "list" && matches!(self.peek(0).kind, TokenKind::Of) {
                    self.pos += 1;
                    let inner = self.parse_type()?;
                    Some(Type::List(Box::new(inner)))
                } else {
                    Some(Type::Group(name))
                }
            }
            _ => {
                self.diags.push(
                    Diagnostic::error(
                        tok.span.clone(),
                        format!("expected type name (got {})", tok.kind.describe()),
                    )
                    .with_hint("Use a type like int32, int64, float64, bool, str, ptr, ptr of int64, or a group name."),
                );
                None
            }
        }
    }

    fn parse_params(&mut self) -> Option<Vec<Param>> {
        if !matches!(self.peek(0).kind, TokenKind::LParen) {
            let tok = self.peek(0).clone();
            self.diags.push(Diagnostic::error(
                tok.span.clone(),
                format!("expected '(' for parameter list (got {})", tok.kind.describe()),
            ));
            return None;
        }
        self.pos += 1;
        let mut params = Vec::new();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::RParen) {
            let (name, span) = self.expect_ident("parameter name")?;
            if !self.expect_colon() {
                return None;
            }
            let ty = self.parse_type()?;
            params.push(Param { name, ty, span });
            if matches!(self.peek(0).kind, TokenKind::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        if matches!(self.peek(0).kind, TokenKind::RParen) {
            self.pos += 1;
        } else {
            let tok = self.peek(0).clone();
            self.diags.push(Diagnostic::error(
                tok.span.clone(),
                format!("expected ')' to close parameter list (got {})", tok.kind.describe()),
            ));
            return None;
        }
        Some(params)
    }

    fn parse_effects(&mut self) -> Option<Vec<Effect>> {
        let mut effects = Vec::new();
        loop {
            let tok = self.peek(0).clone();
            let eff_name = match &tok.kind {
                TokenKind::Memory => Some("memory"),
                TokenKind::Ident(s) => Some(s.as_str()),
                _ => None,
            };
            match eff_name.and_then(Effect::from_name) {
                Some(eff) => {
                    self.pos += 1;
                    effects.push(eff);
                }
                None => {
                    self.diags.push(
                        Diagnostic::error(
                            tok.span.clone(),
                            format!("expected effect name after 'needs' (got {})", tok.kind.describe()),
                        )
                        .with_hint("Valid effects are: io, files, memory, ffi (for example: needs files, io)."),
                    );
                    return None;
                }
            }
            if matches!(self.peek(0).kind, TokenKind::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        Some(effects)
    }

    fn parse_derives(&mut self) -> Option<Vec<DeriveTrait>> {
        self.pos += 1; // consume '@'
        let name_tok = self.peek(0).clone();
        match &name_tok.kind {
            TokenKind::Ident(s) if s == "derive" => {
                self.pos += 1;
            }
            _ => {
                self.diags.push(
                    Diagnostic::error(
                        name_tok.span.clone(),
                        format!("unknown attribute '@{}'", name_tok.lexeme),
                    )
                    .with_hint("Use '@derive(eq, show, json)' directly above a 'group' definition."),
                );
                return None;
            }
        }
        if !matches!(self.peek(0).kind, TokenKind::LParen) {
            let bad = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(bad.span.clone(), "expected '(' after '@derive'")
                    .with_hint("Write derives like: @derive(eq, show, json)"),
            );
            return None;
        }
        self.pos += 1;
        let mut derives = Vec::new();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::RParen) {
            let tok = self.peek(0).clone();
            let tname = match &tok.kind {
                TokenKind::Ident(s) => Some(s.as_str()),
                _ => None,
            };
            match tname.and_then(DeriveTrait::from_name) {
                Some(dt) => {
                    self.pos += 1;
                    if !derives.contains(&dt) {
                        derives.push(dt);
                    }
                }
                None => {
                    self.diags.push(
                        Diagnostic::error(
                            tok.span.clone(),
                            format!("unknown derive trait {}", tok.kind.describe()),
                        )
                        .with_hint("Supported @derive traits are: eq, show, json."),
                    );
                    return None;
                }
            }
            if matches!(self.peek(0).kind, TokenKind::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        if matches!(self.peek(0).kind, TokenKind::RParen) {
            self.pos += 1;
        } else {
            let bad = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(bad.span.clone(), "expected ')' to close '@derive(...)'"),
            );
            return None;
        }
        self.expect_newline_or_eof();
        self.skip_newlines();
        Some(derives)
    }

    fn parse_group_stmt(&mut self, derives: Vec<DeriveTrait>, start_span: Span) -> Option<Stmt> {
        self.pos += 1; // consume 'group'
        let (name, _) = self.expect_ident("group name")?;
        self.expect_colon();
        if matches!(self.peek(0).kind, TokenKind::Newline) {
            self.pos += 1;
        }
        self.skip_newlines();
        if !matches!(self.peek(0).kind, TokenKind::Indent) {
            let bad = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(bad.span.clone(), "expected indented group fields")
                    .with_hint("Indent each field by 4 spaces, for example:    hp: int32"),
            );
            return None;
        }
        self.pos += 1;
        let mut fields = Vec::new();
        self.skip_newlines();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Dedent) {
            let Some((fname, fspan)) = self.expect_ident("field name") else {
                self.sync_line();
                self.skip_newlines();
                continue;
            };
            if !self.expect_colon() {
                self.sync_line();
                self.skip_newlines();
                continue;
            }
            if let Some(fty) = self.parse_type() {
                fields.push(GroupField { name: fname, ty: fty, span: fspan });
            }
            self.expect_newline_or_eof();
            self.skip_newlines();
        }
        if matches!(self.peek(0).kind, TokenKind::Dedent) {
            self.pos += 1;
        }
        Some(Stmt {
            kind: StmtKind::Group { name, derives, fields },
            span: start_span,
        })
    }

    fn parse_choice_stmt(&mut self, start_span: Span) -> Option<Stmt> {
        self.pos += 1; // consume 'choice'
        let (name, _) = self.expect_ident("choice name")?;
        self.expect_colon();
        if matches!(self.peek(0).kind, TokenKind::Newline) {
            self.pos += 1;
        }
        self.skip_newlines();
        if !matches!(self.peek(0).kind, TokenKind::Indent) {
            let bad = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(bad.span.clone(), "expected indented choice variants")
                    .with_hint("Indent each variant by 4 spaces, for example:    Idle"),
            );
            return None;
        }
        self.pos += 1;
        let mut variants = Vec::new();
        self.skip_newlines();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Dedent) {
            let Some((vname, vspan)) = self.expect_ident("variant name") else {
                self.sync_line();
                self.skip_newlines();
                continue;
            };
            let fields = if matches!(self.peek(0).kind, TokenKind::LParen) {
                match self.parse_params() {
                    Some(ps) => ps
                        .into_iter()
                        .map(|p| GroupField {
                            name: p.name,
                            ty: p.ty,
                            span: p.span,
                        })
                        .collect(),
                    None => {
                        self.sync_line();
                        self.skip_newlines();
                        continue;
                    }
                }
            } else {
                Vec::new()
            };
            variants.push(ChoiceVariant {
                name: vname,
                fields,
                span: vspan,
            });
            self.expect_newline_or_eof();
            self.skip_newlines();
        }
        if matches!(self.peek(0).kind, TokenKind::Dedent) {
            self.pos += 1;
        }
        Some(Stmt {
            kind: StmtKind::Choice { name, variants },
            span: start_span,
        })
    }

    fn parse_match_stmt(&mut self, start_span: Span) -> Option<Stmt> {
        self.pos += 1; // consume 'match'
        let scrutinee = self.parse_expr()?;
        self.expect_colon();
        if matches!(self.peek(0).kind, TokenKind::Newline) {
            self.pos += 1;
        }
        self.skip_newlines();
        if !matches!(self.peek(0).kind, TokenKind::Indent) {
            let bad = self.peek(0).clone();
            self.diags.push(
                Diagnostic::error(bad.span.clone(), "expected indented match arms")
                    .with_hint("Write each arm indented by 4 spaces, for example:    Idle -> say \"Waiting\""),
            );
            return None;
        }
        self.pos += 1;
        let mut arms = Vec::new();
        self.skip_newlines();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Dedent) {
            let arm_tok = self.peek(0).clone();
            let pattern = match &arm_tok.kind {
                TokenKind::Ident(s) if s == "_" => {
                    self.pos += 1;
                    MatchPattern::Wildcard
                }
                TokenKind::Ident(vname) => {
                    let vname = vname.clone();
                    self.pos += 1;
                    let mut bindings = Vec::new();
                    if matches!(self.peek(0).kind, TokenKind::LParen) {
                        self.pos += 1;
                        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::RParen) {
                            let Some((bname, _)) = self.expect_ident("pattern binding name") else {
                                self.sync_line();
                                break;
                            };
                            bindings.push(bname);
                            if matches!(self.peek(0).kind, TokenKind::Comma) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                        if matches!(self.peek(0).kind, TokenKind::RParen) {
                            self.pos += 1;
                        } else {
                            let bad = self.peek(0).clone();
                            self.diags.push(Diagnostic::error(
                                bad.span.clone(),
                                "expected ')' to close match pattern bindings",
                            ));
                            self.sync_line();
                            self.skip_newlines();
                            continue;
                        }
                    }
                    MatchPattern::Variant {
                        name: vname,
                        bindings,
                    }
                }
                _ => {
                    self.diags.push(
                        Diagnostic::error(
                            arm_tok.span.clone(),
                            format!(
                                "expected variant name or '_' in match arm (got {})",
                                arm_tok.kind.describe()
                            ),
                        )
                        .with_hint("Write match arms like: Loading(p) -> say \"Loading: {p}%\""),
                    );
                    self.sync_line();
                    self.skip_newlines();
                    continue;
                }
            };
            if !matches!(self.peek(0).kind, TokenKind::Arrow) {
                let bad = self.peek(0).clone();
                self.diags.push(
                    Diagnostic::error(
                        bad.span.clone(),
                        format!(
                            "expected '->' in match arm (got {})",
                            bad.kind.describe()
                        ),
                    )
                    .with_hint("Put '->' between the variant pattern and its action."),
                );
                self.sync_line();
                self.skip_newlines();
                continue;
            }
            self.pos += 1; // consume '->'
            let body = if matches!(self.peek(0).kind, TokenKind::Newline) {
                self.parse_block()
            } else {
                match self.parse_stmt() {
                    Some(s) => vec![s],
                    None => Vec::new(),
                }
            };
            arms.push(MatchArm {
                pattern,
                body,
                span: arm_tok.span,
            });
            self.skip_newlines();
        }
        if matches!(self.peek(0).kind, TokenKind::Dedent) {
            self.pos += 1;
        }
        Some(Stmt {
            kind: StmtKind::Match { scrutinee, arms },
            span: start_span,
        })
    }

    pub fn parse_program(&mut self) -> Program {
        let mut statements = Vec::new();
        self.skip_newlines();
        while !self.is_eof() {
            let before = self.pos;
            if let Some(stmt) = self.parse_stmt() {
                statements.push(stmt);
            } else {
                self.sync_line();
            }
            if self.pos == before && !self.is_eof() {
                self.pos += 1;
            }
            self.skip_newlines();
        }
        Program { statements }
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Use => {
                self.pos += 1;
                let (path, _) = self.expect_str("import path")?;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Use(path), span: tok.span })
            }
            TokenKind::Link => {
                self.pos += 1;
                let (lib, _) = self.expect_str("library name")?;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Link(lib), span: tok.span })
            }
            TokenKind::External => {
                self.pos += 1;
                if !matches!(self.peek(0).kind, TokenKind::To) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected 'to' after 'external' (got {})", bad.kind.describe()),
                        )
                        .with_hint("Declare C functions like: external to sqrt(x: float64) -> float64"),
                    );
                    return None;
                }
                self.pos += 1;
                let (name, _) = self.expect_ident("external function name")?;
                let params = self.parse_params()?;
                let return_type = if matches!(self.peek(0).kind, TokenKind::Arrow) {
                    self.pos += 1;
                    self.parse_type()?
                } else {
                    Type::Void
                };
                self.expect_newline_or_eof();
                Some(Stmt {
                    kind: StmtKind::External { name, params, return_type },
                    span: tok.span,
                })
            }
            TokenKind::To => {
                self.pos += 1;
                let (name, _) = self.expect_ident("function name")?;
                let params = self.parse_params()?;
                let return_type = if matches!(self.peek(0).kind, TokenKind::Arrow) {
                    self.pos += 1;
                    self.parse_type()?
                } else {
                    Type::Void
                };
                let mut effects = Vec::new();
                let mut can_fail = false;
                loop {
                    if matches!(self.peek(0).kind, TokenKind::Needs) {
                        self.pos += 1;
                        let parsed = self.parse_effects()?;
                        for e in parsed {
                            if !effects.contains(&e) {
                                effects.push(e);
                            }
                        }
                    } else if matches!(self.peek(0).kind, TokenKind::Can) {
                        self.pos += 1;
                        if !matches!(self.peek(0).kind, TokenKind::Fail) {
                            let bad = self.peek(0).clone();
                            self.diags.push(
                                Diagnostic::error(
                                    bad.span.clone(),
                                    format!("expected 'fail' after 'can' (got {})", bad.kind.describe()),
                                )
                                .with_hint("Write fallible functions like: to divide(a: int64, b: int64) -> int64 can fail:"),
                            );
                            return None;
                        }
                        self.pos += 1;
                        can_fail = true;
                    } else {
                        break;
                    }
                }
                self.expect_colon();
                let body = self.parse_block();
                Some(Stmt {
                    kind: StmtKind::Fn {
                        name,
                        params,
                        return_type,
                        effects,
                        can_fail,
                        body,
                    },
                    span: tok.span,
                })
            }
            TokenKind::Test => {
                self.pos += 1;
                let (name, _) = self.expect_str("test name")?;
                self.expect_colon();
                let body = self.parse_block();
                Some(Stmt { kind: StmtKind::Test { name, body }, span: tok.span })
            }
            TokenKind::Fuzz => {
                self.pos += 1;
                let (name, _) = self.expect_str("fuzz name")?;
                if !matches!(self.peek(0).kind, TokenKind::With) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected 'with' in fuzz block (got {})", bad.kind.describe()),
                        )
                        .with_hint("Write fuzz tests like: fuzz \"identity\" with x: int64:"),
                    );
                    return None;
                }
                self.pos += 1;
                let mut params = Vec::new();
                loop {
                    let (pname, pspan) = self.expect_ident("fuzz parameter name")?;
                    if !self.expect_colon() {
                        return None;
                    }
                    let pty = self.parse_type()?;
                    params.push(FuzzParam { name: pname, ty: pty, span: pspan });
                    if matches!(self.peek(0).kind, TokenKind::Comma) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                self.expect_colon();
                let body = self.parse_block();
                Some(Stmt { kind: StmtKind::Fuzz { name, params, body }, span: tok.span })
            }
            TokenKind::AtSign => {
                let derives = self.parse_derives()?;
                if !matches!(self.peek(0).kind, TokenKind::Group) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected 'group' after '@derive(...)' (got {})", bad.kind.describe()),
                        )
                        .with_hint("Place '@derive(eq, show, json)' directly above a 'group' definition."),
                    );
                    return None;
                }
                self.parse_group_stmt(derives, tok.span)
            }
            TokenKind::Group => self.parse_group_stmt(Vec::new(), tok.span),
            TokenKind::Choice => self.parse_choice_stmt(tok.span),
            TokenKind::Match => self.parse_match_stmt(tok.span),
            TokenKind::Require => {
                self.pos += 1;
                let cond = self.parse_expr()?;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Require(cond), span: tok.span })
            }
            TokenKind::Ensure => {
                self.pos += 1;
                let cond = self.parse_expr()?;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Ensure(cond), span: tok.span })
            }
            TokenKind::With => {
                self.pos += 1;
                let mock_tok = self.peek(0).clone();
                match &mock_tok.kind {
                    TokenKind::Ident(s) if s == "mock" => {
                        self.pos += 1;
                    }
                    _ => {
                        self.diags.push(
                            Diagnostic::error(
                                mock_tok.span.clone(),
                                format!("expected 'mock' after 'with' (got {})", mock_tok.kind.describe()),
                            )
                            .with_hint("Use 'with mock files:' or 'with mock io:'."),
                        );
                        return None;
                    }
                }
                let kind_tok = self.peek(0).clone();
                let kind_name = match &kind_tok.kind {
                    TokenKind::Ident(s) => Some(s.as_str()),
                    _ => None,
                };
                let Some(kind) = kind_name.and_then(MockKind::from_name) else {
                    self.diags.push(
                        Diagnostic::error(
                            kind_tok.span.clone(),
                            format!("expected 'files' or 'io' after 'with mock' (got {})", kind_tok.kind.describe()),
                        )
                        .with_hint("Supported mocks are: 'with mock files:' and 'with mock io:'."),
                    );
                    return None;
                };
                self.pos += 1;
                self.expect_colon();
                let body = self.parse_block();
                Some(Stmt { kind: StmtKind::WithMock { kind, body }, span: tok.span })
            }
            TokenKind::Parallel => {
                self.pos += 1;
                self.expect_colon();
                if matches!(self.peek(0).kind, TokenKind::Newline) {
                    self.pos += 1;
                }
                self.skip_newlines();
                if !matches!(self.peek(0).kind, TokenKind::Indent) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(bad.span.clone(), "expected indented 'task' statements inside 'parallel:'")
                            .with_hint("Indent each task by 4 spaces, for example:    task a = work(1)"),
                    );
                    return None;
                }
                self.pos += 1;
                let mut tasks = Vec::new();
                self.skip_newlines();
                while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::Dedent) {
                    let t_tok = self.peek(0).clone();
                    if !matches!(t_tok.kind, TokenKind::Task) {
                        self.diags.push(
                            Diagnostic::error(
                                t_tok.span.clone(),
                                format!("only 'task' statements are allowed inside 'parallel:' (got {})", t_tok.kind.describe()),
                            )
                            .with_hint("Write concurrent work as: task name = compute(arg)"),
                        );
                        self.sync_line();
                        self.skip_newlines();
                        continue;
                    }
                    self.pos += 1;
                    let Some((tname, tspan)) = self.expect_ident("task result name") else {
                        self.sync_line();
                        self.skip_newlines();
                        continue;
                    };
                    if !matches!(self.peek(0).kind, TokenKind::Eq) {
                        let bad = self.peek(0).clone();
                        self.diags.push(
                            Diagnostic::error(
                                bad.span.clone(),
                                format!("expected '=' after task name '{tname}' (got {})", bad.kind.describe()),
                            )
                            .with_hint("Write tasks as: task a = heavy_sum(100)"),
                        );
                        self.sync_line();
                        self.skip_newlines();
                        continue;
                    }
                    self.pos += 1;
                    if let Some(call) = self.parse_expr() {
                        tasks.push(TaskStmt { name: tname, call, span: tspan });
                    }
                    self.expect_newline_or_eof();
                    self.skip_newlines();
                }
                if matches!(self.peek(0).kind, TokenKind::Dedent) {
                    self.pos += 1;
                }
                Some(Stmt { kind: StmtKind::Parallel { tasks }, span: tok.span })
            }
            TokenKind::Memory => {
                self.pos += 1;
                let size = self.parse_expr()?;
                if !matches!(self.peek(0).kind, TokenKind::Bytes) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected 'bytes' in memory block (got {})", bad.kind.describe()),
                        )
                        .with_hint("Write memory blocks as: memory 1024 bytes as box:"),
                    );
                    return None;
                }
                self.pos += 1;
                if !matches!(self.peek(0).kind, TokenKind::As) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected 'as' in memory block (got {})", bad.kind.describe()),
                        )
                        .with_hint("Write memory blocks as: memory 1024 bytes as box:"),
                    );
                    return None;
                }
                self.pos += 1;
                let (name, _) = self.expect_ident("memory block name")?;
                self.expect_colon();
                let body = self.parse_block();
                Some(Stmt { kind: StmtKind::Memory { size, name, body }, span: tok.span })
            }
            TokenKind::Say => {
                self.pos += 1;
                let expr = self.parse_expr()?;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Say(expr), span: tok.span })
            }
            TokenKind::Give => {
                self.pos += 1;
                let value = if matches!(self.peek(0).kind, TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Give(value), span: tok.span })
            }
            TokenKind::Fail => {
                self.pos += 1;
                let msg = self.parse_expr()?;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Fail(msg), span: tok.span })
            }
            TokenKind::Expect => {
                self.pos += 1;
                let cond = self.parse_expr()?;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Expect(cond), span: tok.span })
            }
            TokenKind::Break => {
                self.pos += 1;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Break, span: tok.span })
            }
            TokenKind::Continue => {
                self.pos += 1;
                self.expect_newline_or_eof();
                Some(Stmt { kind: StmtKind::Continue, span: tok.span })
            }
            TokenKind::If => {
                self.pos += 1;
                let condition = self.parse_expr()?;
                self.expect_colon();
                let then_body = self.parse_block();
                let mut else_ifs = Vec::new();
                let mut else_body = Vec::new();

                loop {
                    let saved = self.pos;
                    self.skip_newlines();
                    if matches!(self.peek(0).kind, TokenKind::Else) {
                        self.pos += 1;
                        if matches!(self.peek(0).kind, TokenKind::If) {
                            self.pos += 1;
                            let cond = self.parse_expr()?;
                            self.expect_colon();
                            let body = self.parse_block();
                            else_ifs.push((cond, body));
                        } else {
                            self.expect_colon();
                            else_body = self.parse_block();
                            break;
                        }
                    } else {
                        self.pos = saved;
                        break;
                    }
                }
                Some(Stmt {
                    kind: StmtKind::If { condition, then_body, else_ifs, else_body },
                    span: tok.span,
                })
            }
            TokenKind::While => {
                self.pos += 1;
                let condition = self.parse_expr()?;
                self.expect_colon();
                let body = self.parse_block();
                Some(Stmt { kind: StmtKind::While { condition, body }, span: tok.span })
            }
            TokenKind::Repeat => {
                self.pos += 1;
                let kind = if let TokenKind::Ident(var) = self.peek(0).kind.clone() {
                    if matches!(self.peek(1).kind, TokenKind::In) {
                        self.pos += 2;
                        let iterable = self.parse_expr()?;
                        RepeatKind::In { var, iterable }
                    } else if matches!(self.peek(1).kind, TokenKind::From) {
                        self.pos += 2;
                        let start = self.parse_expr()?;
                        if !matches!(self.peek(0).kind, TokenKind::To) {
                            let bad = self.peek(0).clone();
                            self.diags.push(
                                Diagnostic::error(
                                    bad.span.clone(),
                                    format!("expected 'to' in repeat range (got {})", bad.kind.describe()),
                                )
                                .with_hint("Write range loops like: repeat i from 1 to 10:"),
                            );
                            return None;
                        }
                        self.pos += 1;
                        let end = self.parse_expr()?;
                        RepeatKind::Range { var, start, end }
                    } else {
                        let count = self.parse_expr()?;
                        if !matches!(self.peek(0).kind, TokenKind::Times) {
                            let bad = self.peek(0).clone();
                            self.diags.push(
                                Diagnostic::error(
                                    bad.span.clone(),
                                    format!("expected 'times' after repeat count (got {})", bad.kind.describe()),
                                )
                                .with_hint("Write counted loops like: repeat 5 times:"),
                            );
                            return None;
                        }
                        self.pos += 1;
                        RepeatKind::Times { count }
                    }
                } else {
                    let count = self.parse_expr()?;
                    if !matches!(self.peek(0).kind, TokenKind::Times) {
                        let bad = self.peek(0).clone();
                        self.diags.push(
                            Diagnostic::error(
                                bad.span.clone(),
                                format!("expected 'times' after repeat count (got {})", bad.kind.describe()),
                            )
                            .with_hint("Write counted loops like: repeat 5 times:"),
                        );
                        return None;
                    }
                    self.pos += 1;
                    RepeatKind::Times { count }
                };
                self.expect_colon();
                let body = self.parse_block();
                Some(Stmt { kind: StmtKind::Repeat { kind, body }, span: tok.span })
            }
            TokenKind::Const => {
                self.pos += 1;
                let (name, _) = self.expect_ident("constant name")?;
                let annotation = if matches!(self.peek(0).kind, TokenKind::Colon) {
                    self.pos += 1;
                    Some(self.parse_type()?)
                } else {
                    None
                };
                if !matches!(self.peek(0).kind, TokenKind::Eq) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected '=' after constant name (got {})", bad.kind.describe()),
                        )
                        .with_hint("Write constants like: const MAX_HP = 100"),
                    );
                    return None;
                }
                self.pos += 1;
                let value = self.parse_expr()?;
                self.expect_newline_or_eof();
                Some(Stmt {
                    kind: StmtKind::Let { name, is_const: true, annotation, value },
                    span: tok.span,
                })
            }
            TokenKind::Ident(ref name) if matches!(self.peek(1).kind, TokenKind::Colon) => {
                let var_name = name.clone();
                self.pos += 2; // ident + ':'
                let annotation = Some(self.parse_type()?);
                if !matches!(self.peek(0).kind, TokenKind::Eq) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected '=' in variable declaration (got {})", bad.kind.describe()),
                        )
                        .with_hint("Initialize typed variables like: score: int32 = 0"),
                    );
                    return None;
                }
                self.pos += 1;
                let value = self.parse_expr()?;
                self.expect_newline_or_eof();
                Some(Stmt {
                    kind: StmtKind::Let { name: var_name, is_const: false, annotation, value },
                    span: tok.span,
                })
            }
            _ => {
                let lhs = self.parse_expr()?;
                let assign_op = match self.peek(0).kind {
                    TokenKind::Eq => Some(AssignOp::Assign),
                    TokenKind::PlusEq => Some(AssignOp::AddAssign),
                    TokenKind::MinusEq => Some(AssignOp::SubAssign),
                    TokenKind::StarEq => Some(AssignOp::MulAssign),
                    TokenKind::SlashEq => Some(AssignOp::DivAssign),
                    _ => None,
                };
                if let Some(op) = assign_op {
                    self.pos += 1;
                    let value = self.parse_expr()?;
                    self.expect_newline_or_eof();
                    if matches!(op, AssignOp::Assign) {
                        if let ExprKind::Ident(name) = lhs.kind {
                            return Some(Stmt {
                                kind: StmtKind::Assign {
                                    target: AssignTarget::Ident(name),
                                    op,
                                    value,
                                },
                                span: tok.span,
                            });
                        }
                    }
                    let target = match lhs.kind {
                        ExprKind::Ident(name) => AssignTarget::Ident(name),
                        ExprKind::Field { target, field } => {
                            AssignTarget::Field { target: *target, field }
                        }
                        ExprKind::Index { target, index } => {
                            AssignTarget::Index { target: *target, index: *index }
                        }
                        ExprKind::ValueAt(ptr_expr) => AssignTarget::ValueAt(*ptr_expr),
                        _ => {
                            self.diags.push(
                                Diagnostic::error(lhs.span.clone(), "invalid assignment target")
                                    .with_hint("Assign to a variable, list element (nums[0]), group field (hero.hp), or pointer (value at p)."),
                            );
                            return None;
                        }
                    };
                    Some(Stmt {
                        kind: StmtKind::Assign { target, op, value },
                        span: tok.span,
                    })
                } else {
                    self.expect_newline_or_eof();
                    Some(Stmt { kind: StmtKind::Expr(lhs), span: tok.span })
                }
            }
        }
    }

    pub fn parse_expr(&mut self) -> Option<Expr> {
        self.parse_binary(1)
    }

    fn infix_bp(kind: &TokenKind) -> Option<(u8, BinaryOp)> {
        match kind {
            TokenKind::Or => Some((1, BinaryOp::Or)),
            TokenKind::And => Some((2, BinaryOp::And)),
            TokenKind::EqEq => Some((3, BinaryOp::Eq)),
            TokenKind::Neq => Some((3, BinaryOp::Neq)),
            TokenKind::Lt => Some((4, BinaryOp::Lt)),
            TokenKind::Lte => Some((4, BinaryOp::Lte)),
            TokenKind::Gt => Some((4, BinaryOp::Gt)),
            TokenKind::Gte => Some((4, BinaryOp::Gte)),
            TokenKind::Plus => Some((5, BinaryOp::Add)),
            TokenKind::Minus => Some((5, BinaryOp::Sub)),
            TokenKind::Star => Some((6, BinaryOp::Mul)),
            TokenKind::Slash => Some((6, BinaryOp::Div)),
            TokenKind::Percent => Some((6, BinaryOp::Mod)),
            _ => None,
        }
    }

    fn parse_binary(&mut self, min_prec: u8) -> Option<Expr> {
        let mut left = self.parse_cast()?;
        while let Some((prec, op)) = Self::infix_bp(&self.peek(0).kind) {
            if prec < min_prec {
                break;
            }
            self.pos += 1;
            let right = self.parse_binary(prec + 1)?;
            let span = left.span.clone();
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Some(left)
    }

    fn parse_cast(&mut self) -> Option<Expr> {
        let mut expr = self.parse_unary()?;
        while matches!(self.peek(0).kind, TokenKind::As) {
            self.pos += 1;
            let target = self.parse_type()?;
            let span = expr.span.clone();
            expr = Expr {
                kind: ExprKind::Cast {
                    expr: Box::new(expr),
                    target,
                },
                span,
            };
        }
        Some(expr)
    }

    fn parse_unary(&mut self) -> Option<Expr> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Minus => {
                self.pos += 1;
                let operand = self.parse_unary()?;
                Some(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Neg,
                        operand: Box::new(operand),
                    },
                    span: tok.span,
                })
            }
            TokenKind::Not => {
                self.pos += 1;
                let operand = self.parse_unary()?;
                Some(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Not,
                        operand: Box::new(operand),
                    },
                    span: tok.span,
                })
            }
            TokenKind::Address => {
                self.pos += 1;
                if !matches!(self.peek(0).kind, TokenKind::Of) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected 'of' after 'address' (got {})", bad.kind.describe()),
                        )
                        .with_hint("Take a pointer using: address of <variable>"),
                    );
                    return None;
                }
                self.pos += 1;
                let target = self.parse_postfix()?;
                Some(Expr {
                    kind: ExprKind::AddressOf(Box::new(target)),
                    span: tok.span,
                })
            }
            TokenKind::Value => {
                self.pos += 1;
                if !matches!(self.peek(0).kind, TokenKind::At) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(
                            bad.span.clone(),
                            format!("expected 'at' after 'value' (got {})", bad.kind.describe()),
                        )
                        .with_hint("Dereference a pointer using: value at <pointer>"),
                    );
                    return None;
                }
                self.pos += 1;
                let target = self.parse_postfix()?;
                Some(Expr {
                    kind: ExprKind::ValueAt(Box::new(target)),
                    span: tok.span,
                })
            }
            TokenKind::Try => {
                self.pos += 1;
                let inner = self.parse_postfix()?;
                Some(Expr {
                    kind: ExprKind::Try(Box::new(inner)),
                    span: tok.span,
                })
            }
            TokenKind::Move => {
                self.pos += 1;
                let (name, _) = self.expect_ident("variable name after 'move'")?;
                Some(Expr {
                    kind: ExprKind::Move(name),
                    span: tok.span,
                })
            }
            TokenKind::Ask => {
                self.pos += 1;
                let prompt = self.parse_unary()?;
                Some(Expr {
                    kind: ExprKind::Ask(Box::new(prompt)),
                    span: tok.span,
                })
            }
            TokenKind::Sizeof => {
                self.pos += 1;
                if !matches!(self.peek(0).kind, TokenKind::LParen) {
                    let bad = self.peek(0).clone();
                    self.diags.push(
                        Diagnostic::error(bad.span.clone(), "expected '(' after 'sizeof'")
                            .with_hint("Write sizeof like: sizeof(int64) or sizeof(Player)"),
                    );
                    return None;
                }
                self.pos += 1;
                let ty = self.parse_type()?;
                if matches!(self.peek(0).kind, TokenKind::RParen) {
                    self.pos += 1;
                } else {
                    let bad = self.peek(0).clone();
                    self.diags.push(Diagnostic::error(bad.span.clone(), "expected ')' after sizeof type"));
                    return None;
                }
                Some(Expr { kind: ExprKind::Sizeof(ty), span: tok.span })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Option<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek(0).kind.clone() {
                TokenKind::LBracket => {
                    self.pos += 1;
                    let index = self.parse_expr()?;
                    if matches!(self.peek(0).kind, TokenKind::RBracket) {
                        self.pos += 1;
                    } else {
                        let bad = self.peek(0).clone();
                        self.diags.push(Diagnostic::error(
                            bad.span.clone(),
                            format!("expected ']' after index (got {})", bad.kind.describe()),
                        ));
                        return None;
                    }
                    let span = expr.span.clone();
                    expr = Expr {
                        kind: ExprKind::Index {
                            target: Box::new(expr),
                            index: Box::new(index),
                        },
                        span,
                    };
                }
                TokenKind::Dot => {
                    self.pos += 1;
                    let (field, fspan) = self.expect_ident("field or method name")?;
                    if matches!(self.peek(0).kind, TokenKind::LParen) {
                        let is_named = matches!(self.peek(1).kind, TokenKind::Ident(_))
                            && matches!(self.peek(2).kind, TokenKind::Colon);
                        if is_named {
                            if let ExprKind::Ident(choice_name) = expr.kind.clone() {
                                let args = self.parse_call_args()?;
                                expr = Expr {
                                    kind: ExprKind::ChoiceInit {
                                        choice_name,
                                        variant: field,
                                        args,
                                    },
                                    span: fspan,
                                };
                                continue;
                            }
                        }
                        self.pos += 1;
                        let mut args = Vec::new();
                        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::RParen) {
                            args.push(self.parse_expr()?);
                            if matches!(self.peek(0).kind, TokenKind::Comma) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                        if matches!(self.peek(0).kind, TokenKind::RParen) {
                            self.pos += 1;
                        } else {
                            let bad = self.peek(0).clone();
                            self.diags.push(Diagnostic::error(bad.span.clone(), "expected ')' after method arguments"));
                            return None;
                        }
                        expr = Expr {
                            kind: ExprKind::Method {
                                target: Box::new(expr),
                                name: field,
                                args,
                            },
                            span: fspan,
                        };
                    } else {
                        expr = Expr {
                            kind: ExprKind::Field {
                                target: Box::new(expr),
                                field,
                            },
                            span: fspan,
                        };
                    }
                }
                _ => break,
            }
        }
        Some(expr)
    }

    fn parse_call_args(&mut self) -> Option<Vec<NamedArg>> {
        self.pos += 1; // consume '('
        let mut args = Vec::new();
        while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::RParen) {
            let name = if let TokenKind::Ident(n) = self.peek(0).kind.clone() {
                if matches!(self.peek(1).kind, TokenKind::Colon) {
                    self.pos += 2;
                    Some(n)
                } else {
                    None
                }
            } else {
                None
            };
            let value = self.parse_expr()?;
            args.push(NamedArg { name, value });
            if matches!(self.peek(0).kind, TokenKind::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        if matches!(self.peek(0).kind, TokenKind::RParen) {
            self.pos += 1;
        } else {
            let bad = self.peek(0).clone();
            self.diags.push(Diagnostic::error(
                bad.span.clone(),
                format!("expected ')' after call arguments (got {})", bad.kind.describe()),
            ));
            return None;
        }
        Some(args)
    }

    fn parse_primary(&mut self) -> Option<Expr> {
        let tok = self.peek(0).clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.pos += 1;
                Some(Expr { kind: ExprKind::Int(v), span: tok.span })
            }
            TokenKind::Float(v) => {
                self.pos += 1;
                Some(Expr { kind: ExprKind::Float(v), span: tok.span })
            }
            TokenKind::True => {
                self.pos += 1;
                Some(Expr { kind: ExprKind::Bool(true), span: tok.span })
            }
            TokenKind::False => {
                self.pos += 1;
                Some(Expr { kind: ExprKind::Bool(false), span: tok.span })
            }
            TokenKind::Null => {
                self.pos += 1;
                Some(Expr { kind: ExprKind::Null, span: tok.span })
            }
            TokenKind::Str(s) => {
                self.pos += 1;
                Some(Expr { kind: ExprKind::Str(s), span: tok.span })
            }
            TokenKind::InterpStr(raw_parts) => {
                self.pos += 1;
                let mut parts = Vec::new();
                for rp in raw_parts {
                    match rp {
                        InterpPartToken::Text(t) => parts.push(InterpPart::Text(t)),
                        InterpPartToken::ExprSource { code, col_offset } => {
                            match lexer::tokenize_fragment(&tok.span.file, &code, tok.span.line, col_offset.saturating_sub(1)) {
                                Ok(sub_tokens) => {
                                    let mut sub_parser = Parser::new(&sub_tokens);
                                    if let Some(sub_expr) = sub_parser.parse_expr() {
                                        if !sub_parser.diags.is_empty() {
                                            self.diags.extend(sub_parser.diags);
                                        } else {
                                            parts.push(InterpPart::Expr(sub_expr));
                                        }
                                    } else {
                                        self.diags.extend(sub_parser.diags);
                                    }
                                }
                                Err(errs) => self.diags.extend(errs),
                            }
                        }
                    }
                }
                Some(Expr { kind: ExprKind::Interp(parts), span: tok.span })
            }
            TokenKind::Ident(name) => {
                self.pos += 1;
                if matches!(self.peek(0).kind, TokenKind::LParen) {
                    let args = self.parse_call_args()?;
                    Some(Expr {
                        kind: ExprKind::Call { callee: name, args },
                        span: tok.span,
                    })
                } else {
                    Some(Expr { kind: ExprKind::Ident(name), span: tok.span })
                }
            }
            TokenKind::LParen => {
                self.pos += 1;
                let inner = self.parse_expr()?;
                if matches!(self.peek(0).kind, TokenKind::RParen) {
                    self.pos += 1;
                } else {
                    let bad = self.peek(0).clone();
                    self.diags.push(Diagnostic::error(bad.span.clone(), "expected ')' to close grouped expression"));
                    return None;
                }
                Some(inner)
            }
            TokenKind::LBracket => {
                self.pos += 1;
                let mut items = Vec::new();
                while !self.is_eof() && !matches!(self.peek(0).kind, TokenKind::RBracket) {
                    items.push(self.parse_expr()?);
                    if matches!(self.peek(0).kind, TokenKind::Comma) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if matches!(self.peek(0).kind, TokenKind::RBracket) {
                    self.pos += 1;
                } else {
                    let bad = self.peek(0).clone();
                    self.diags.push(Diagnostic::error(bad.span.clone(), "expected ']' to close list literal"));
                    return None;
                }
                Some(Expr { kind: ExprKind::List(items), span: tok.span })
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    tok.span.clone(),
                    format!("expected expression (got {})", tok.kind.describe()),
                ));
                None
            }
        }
    }
}

pub fn parse(tokens: &[Token]) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser::new(tokens);
    let program = parser.parse_program();
    if parser.diags.is_empty() {
        Ok(program)
    } else {
        Err(parser.diags)
    }
}
