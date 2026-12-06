use crate::ast::*;
use crate::lexer::{self, StringPart, Token, TokenKind};
use crate::span::{Diagnostic, Span};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_next(&self) -> Option<&Token> {
        self.tokens.get(self.pos + 1)
    }

    fn prev_span(&self) -> Span {
        if self.pos > 0 {
            self.tokens[self.pos - 1].span
        } else {
            self.peek().span
        }
    }

    fn advance(&mut self) -> &Token {
        let idx = self.pos.min(self.tokens.len() - 1);
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        &self.tokens[idx]
    }

    fn check(&self, kind: &TokenKind) -> bool {
        &self.peek().kind == kind
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<&Token, Diagnostic> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            let tok = self.peek();
            Err(Diagnostic::new(
                format!("expected {}, found {:?}", what, tok.kind),
                tok.span,
            ))
        }
    }

    fn expect_ident(&mut self, what: &str) -> Result<(String, Span), Diagnostic> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(name) => {
                self.advance();
                Ok((name, tok.span))
            }
            _ => Err(Diagnostic::new(
                format!("expected {}, found {:?}", what, tok.kind),
                tok.span,
            )),
        }
    }

    fn expect_upper_ident(&mut self, what: &str) -> Result<(String, Span), Diagnostic> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::UpperIdent(name) => {
                self.advance();
                Ok((name, tok.span))
            }
            _ => Err(Diagnostic::new(
                format!("expected {}, found {:?}", what, tok.kind),
                tok.span,
            )),
        }
    }

    pub fn parse_module(&mut self) -> Result<Module, Diagnostic> {
        let mut imports = Vec::new();
        let mut consts = Vec::new();
        let mut types = Vec::new();
        let mut functions = Vec::new();
        let mut tests = Vec::new();

        while !self.check(&TokenKind::Eof) {
            let start = self.peek().span;
            if self.eat(&TokenKind::Import) {
                imports.push(self.parse_import_def(start)?);
                continue;
            }
            let is_pub = self.eat(&TokenKind::Pub);

            match &self.peek().kind {
                TokenKind::Type => types.push(self.parse_type_def(is_pub, start)?),
                TokenKind::Const => consts.push(self.parse_const_def(is_pub, start)?),
                TokenKind::Fn => functions.push(self.parse_fn_def(is_pub, start)?),
                TokenKind::Ident(s) if s == "test" => {
                    if is_pub {
                        return Err(Diagnostic::new(
                            "test declarations cannot be `pub`",
                            start,
                        ));
                    }
                    tests.push(self.parse_test_def(start)?);
                }
                other => {
                    return Err(Diagnostic::new(
                        format!(
                            "expected `import`, `const`, `type`, `fn`, or `test` declaration, found {:?}",
                            other
                        ),
                        self.peek().span,
                    ));
                }
            }
        }

        Ok(Module {
            imports,
            consts,
            types,
            functions,
            tests,
        })
    }

    fn parse_test_def(&mut self, start: Span) -> Result<TestDef, Diagnostic> {
        self.advance();
        let tok = self.peek().clone();
        let name = match tok.kind {
            TokenKind::StringLit(n) => {
                self.advance();
                if n.is_empty() {
                    return Err(Diagnostic::new("test name cannot be empty", tok.span));
                }
                n
            }
            TokenKind::StringInterp(_) => {
                return Err(Diagnostic::new(
                    "test name must be a plain string literal, not an interpolated string",
                    tok.span,
                ));
            }
            _ => {
                return Err(Diagnostic::new(
                    format!("expected string literal for test name, found {:?}", tok.kind),
                    tok.span,
                ));
            }
        };
        let body = self.parse_block()?;
        let end = body.span.end;
        Ok(TestDef {
            name,
            is_root: true,
            body,
            span: Span::new(start.start, end),
        })
    }

    fn parse_const_def(&mut self, is_pub: bool, start: Span) -> Result<ConstDef, Diagnostic> {
        self.expect(&TokenKind::Const, "`const`")?;
        let tok = self.peek().clone();
        let name = match tok.kind {
            TokenKind::UpperIdent(n) | TokenKind::Ident(n) => {
                self.advance();
                n
            }
            _ => {
                return Err(Diagnostic::new(
                    format!("expected constant name, found {:?}", tok.kind),
                    tok.span,
                ));
            }
        };
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        self.expect(&TokenKind::Eq, "`=`")?;
        let value = self.parse_expr(0)?;
        let span = start.merge(value.span);
        Ok(ConstDef {
            is_pub,
            name,
            ty,
            value,
            span,
        })
    }

    fn parse_import_def(&mut self, start: Span) -> Result<ImportDef, Diagnostic> {
        let alias = if matches!(self.peek().kind, TokenKind::Ident(_)) {
            let (name, _) = self.expect_ident("import alias")?;
            Some(name)
        } else {
            None
        };
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::StringLit(path) => {
                self.advance();
                Ok(ImportDef {
                    alias,
                    path,
                    span: start.merge(tok.span),
                })
            }
            other => Err(Diagnostic::new(
                format!("expected package path string in `import`, found {:?}", other),
                tok.span,
            )),
        }
    }

    fn parse_type_def(&mut self, is_pub: bool, start: Span) -> Result<TypeDef, Diagnostic> {
        self.expect(&TokenKind::Type, "`type`")?;
        let (name, _) = self.expect_upper_ident("type name")?;

        let mut type_params = Vec::new();
        if self.eat(&TokenKind::LParen) {
            while !self.check(&TokenKind::RParen) {
                let (param, _) = self.expect_ident("type parameter")?;
                type_params.push(param);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RParen, "`)`")?;
        }

        self.expect(&TokenKind::LBrace, "`{`")?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let (vname, vstart) = self.expect_upper_ident("variant name")?;
            let mut fields = Vec::new();
            if self.eat(&TokenKind::LParen) {
                while !self.check(&TokenKind::RParen) {
                    let fstart = self.peek().span;
                    let field_name = if matches!(self.peek().kind, TokenKind::Ident(_))
                        && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::Colon))
                    {
                        let (fname, _) = self.expect_ident("field name")?;
                        self.advance();
                        Some(fname)
                    } else {
                        None
                    };
                    let ty = self.parse_type_expr()?;
                    let fspan = fstart.merge(ty.span);
                    fields.push(FieldDef {
                        name: field_name,
                        ty,
                        span: fspan,
                    });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RParen, "`)`")?;
            }
            let vend = self.prev_span();
            variants.push(Variant {
                name: vname,
                fields,
                span: vstart.merge(vend),
            });
            self.eat(&TokenKind::Comma);
        }
        let rbrace = self.expect(&TokenKind::RBrace, "`}`")?.span;

        Ok(TypeDef {
            is_pub,
            name,
            type_params,
            variants,
            span: start.merge(rbrace),
        })
    }

    fn parse_fn_def(&mut self, is_pub: bool, start: Span) -> Result<FnDef, Diagnostic> {
        self.expect(&TokenKind::Fn, "`fn`")?;
        let (name, _) = self.expect_ident("function name")?;
        self.expect(&TokenKind::LParen, "`(`")?;

        let mut params = Vec::new();
        let mut extra_stmts = Vec::new();
        while !self.check(&TokenKind::RParen) {
            let is_pat = matches!(self.peek().kind, TokenKind::UpperIdent(_))
                || (matches!(self.peek().kind, TokenKind::Ident(_))
                    && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::Dot)));
            if is_pat {
                let pattern = self.parse_pattern()?;
                let pstart = pattern.span;
                self.expect(&TokenKind::Colon, "`:`")?;
                let mode = if self.eat(&TokenKind::Amp) {
                    ParamMode::Ref
                } else if self.eat(&TokenKind::Mut) {
                    return Err(Diagnostic::new(
                        "cannot destructure a `mut` parameter directly; bind a variable name and mutate its fields instead",
                        self.prev_span(),
                    ));
                } else {
                    ParamMode::Owned
                };
                let ty = self.parse_type_expr()?;
                if self.check(&TokenKind::Eq) {
                    return Err(Diagnostic::new(
                        "destructured parameters cannot have default values",
                        self.peek().span,
                    ));
                }
                let pspan = pstart.merge(ty.span);
                let synth_name = format!("__destruct_param_{}", params.len());
                params.push(Param {
                    name: synth_name.clone(),
                    mode,
                    ty,
                    default: None,
                    span: pspan,
                });
                let rhs = if mode == ParamMode::Ref {
                    Expr {
                        kind: ExprKind::Borrow {
                            mutable: false,
                            inner: Box::new(Expr {
                                kind: ExprKind::Var(synth_name),
                                span: pspan,
                            }),
                        },
                        span: pspan,
                    }
                } else {
                    Expr {
                        kind: ExprKind::Var(synth_name),
                        span: pspan,
                    }
                };
                extra_stmts.push(Stmt::LetPat {
                    pattern,
                    value: rhs,
                    span: pspan,
                });
            } else {
                let (pname, pstart) = self.expect_ident("parameter name")?;
                self.expect(&TokenKind::Colon, "`:`")?;
                let mode = if self.eat(&TokenKind::Amp) {
                    ParamMode::Ref
                } else if self.eat(&TokenKind::Mut) {
                    ParamMode::Mut
                } else {
                    ParamMode::Owned
                };
                let ty = self.parse_type_expr()?;
                let default = if self.eat(&TokenKind::Eq) {
                    Some(self.parse_expr(0)?)
                } else {
                    None
                };
                let end_span = default.as_ref().map(|d| d.span).unwrap_or(ty.span);
                let pspan = pstart.merge(end_span);
                params.push(Param {
                    name: pname,
                    mode,
                    ty,
                    default,
                    span: pspan,
                });
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)`")?;

        let ret_type = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };

        let mut body = self.parse_block()?;
        if !extra_stmts.is_empty() {
            extra_stmts.append(&mut body.stmts);
            body.stmts = extra_stmts;
        }
        let end = body.span;
        Ok(FnDef {
            is_pub,
            name,
            params,
            ret_type,
            body,
            span: start.merge(end),
        })
    }

    fn parse_array_len(&mut self) -> Result<ArrayLen, Diagnostic> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::IntLit(n, suffix) => {
                self.advance();
                if suffix.is_some() {
                    return Err(Diagnostic::new(
                        "fixed-size array length cannot have a type suffix",
                        tok.span,
                    ));
                }
                if n < 1 || n > usize::MAX as u64 {
                    return Err(Diagnostic::new(
                        "fixed-size array length must be at least 1",
                        tok.span,
                    ));
                }
                Ok(ArrayLen::Int(n as usize))
            }
            TokenKind::UpperIdent(name) => {
                self.advance();
                Ok(ArrayLen::Const {
                    module: None,
                    name,
                    span: tok.span,
                })
            }
            TokenKind::Ident(s) => {
                self.advance();
                if self.eat(&TokenKind::Dot) {
                    let next = self.peek().clone();
                    match next.kind {
                        TokenKind::UpperIdent(n) | TokenKind::Ident(n) => {
                            self.advance();
                            Ok(ArrayLen::Const {
                                module: Some(s),
                                name: n,
                                span: tok.span.merge(next.span),
                            })
                        }
                        other => Err(Diagnostic::new(
                            format!("expected constant name after `.`, found {:?}", other),
                            next.span,
                        )),
                    }
                } else {
                    Ok(ArrayLen::Const {
                        module: None,
                        name: s,
                        span: tok.span,
                    })
                }
            }
            other => Err(Diagnostic::new(
                format!(
                    "expected positive integer or constant name for array length, found {:?}",
                    other
                ),
                tok.span,
            )),
        }
    }

    fn parse_type_expr(&mut self) -> Result<TypeExpr, Diagnostic> {
        if self.check(&TokenKind::LBracket) {
            let start = self.advance().span;
            let elem = self.parse_type_expr()?;
            self.expect(&TokenKind::Semicolon, "`;`")?;
            let len = self.parse_array_len()?;
            let end = self.expect(&TokenKind::RBracket, "`]`")?.span;
            return Ok(TypeExpr {
                module: None,
                name: "__Array".to_string(),
                args: vec![elem],
                array_len: Some(len),
                fn_sig: None,
                span: start.merge(end),
            });
        }

        if self.check(&TokenKind::Fn) {
            let start = self.advance().span;
            let (params, ret, end) = self.parse_fn_type_sig()?;
            return Ok(TypeExpr {
                module: None,
                name: "__Fn".to_string(),
                args: Vec::new(),
                array_len: None,
                fn_sig: Some((params, ret)),
                span: start.merge(end),
            });
        }

        if matches!(&self.peek().kind, TokenKind::UpperIdent(n) if n == "Fn")
            && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::LParen))
        {
            let start = self.advance().span;
            let (params, ret, end) = self.parse_fn_type_sig()?;
            return Ok(TypeExpr {
                module: None,
                name: "__OwnedFn".to_string(),
                args: Vec::new(),
                array_len: None,
                fn_sig: Some((params, ret)),
                span: start.merge(end),
            });
        }

        let tok = self.peek().clone();
        let (module, name, start) = match tok.kind {
            TokenKind::UpperIdent(n) => {
                self.advance();
                (None, n, tok.span)
            }
            TokenKind::Ident(n) => {
                self.advance();
                if self.eat(&TokenKind::Dot) {
                    let (tname, _) = self.expect_upper_ident("type name")?;
                    (Some(n), tname, tok.span)
                } else {
                    (None, n, tok.span)
                }
            }
            TokenKind::Nil => {
                self.advance();
                (None, "Nil".to_string(), tok.span)
            }
            _ => {
                return Err(Diagnostic::new(
                    format!("expected type name, found {:?}", tok.kind),
                    tok.span,
                ));
            }
        };

        let mut args = Vec::new();
        let mut end = self.prev_span();
        if !self.peek().newline_before && self.eat(&TokenKind::LParen) {
            while !self.check(&TokenKind::RParen) {
                args.push(self.parse_type_expr()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            end = self.expect(&TokenKind::RParen, "`)`")?.span;
        }

        Ok(TypeExpr {
            module,
            name,
            args,
            array_len: None,
            fn_sig: None,
            span: start.merge(end),
        })
    }

    fn parse_block(&mut self) -> Result<Block, Diagnostic> {
        let lbrace = self.expect(&TokenKind::LBrace, "`{`")?.span;
        let mut stmts = Vec::new();
        let mut tail = None;

        while !self.check(&TokenKind::RBrace) {
            if self.check(&TokenKind::Eof) {
                return Err(Diagnostic::new("unclosed block `{`", lbrace));
            }
            match &self.peek().kind {
                TokenKind::Let => {
                    stmts.push(self.parse_let_stmt()?);
                }
                TokenKind::While => {
                    stmts.push(self.parse_while_stmt()?);
                }
                TokenKind::For => {
                    stmts.push(self.parse_for_stmt()?);
                }
                TokenKind::Defer => {
                    stmts.push(self.parse_defer_stmt()?);
                }
                _ => {
                    let expr = self.parse_expr(0)?;
                    match self.try_finish_assign(expr)? {
                        Ok(stmt) => stmts.push(stmt),
                        Err(expr) => {
                            if self.check(&TokenKind::RBrace) {
                                tail = Some(Box::new(expr));
                            } else {
                                stmts.push(Stmt::Expr(expr));
                            }
                        }
                    }
                }
            }
        }

        let rbrace = self.expect(&TokenKind::RBrace, "`}`")?.span;
        Ok(Block {
            stmts,
            tail,
            span: lbrace.merge(rbrace),
        })
    }

    fn try_finish_assign(&mut self, expr: Expr) -> Result<Result<Stmt, Expr>, Diagnostic> {
        if self.eat(&TokenKind::Eq) {
            let target = expr_to_assign_target(expr)?;
            let value = self.parse_expr(0)?;
            let span = target.span.merge(value.span);
            return Ok(Ok(Stmt::Assign {
                target,
                value,
                span,
            }));
        }
        if let Some(op) = self.eat_compound_assign_op() {
            let lhs_expr = expr.clone();
            let target = expr_to_assign_target(expr)?;
            let rhs = self.parse_expr(0)?;
            let value_span = lhs_expr.span.merge(rhs.span);
            let span = target.span.merge(rhs.span);
            let value = Expr {
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs_expr),
                    rhs: Box::new(rhs),
                },
                span: value_span,
            };
            return Ok(Ok(Stmt::Assign {
                target,
                value,
                span,
            }));
        }
        Ok(Err(expr))
    }

    fn eat_compound_assign_op(&mut self) -> Option<BinaryOp> {
        let op = match self.peek().kind {
            TokenKind::PlusEq => BinaryOp::Add,
            TokenKind::MinusEq => BinaryOp::Sub,
            TokenKind::StarEq => BinaryOp::Mul,
            TokenKind::SlashEq => BinaryOp::Div,
            TokenKind::PercentEq => BinaryOp::Mod,
            _ => return None,
        };
        self.advance();
        Some(op)
    }

    fn parse_let_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.expect(&TokenKind::Let, "`let`")?.span;
        let is_plain_let = self.check(&TokenKind::Mut)
            || (matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(
                    self.peek_next().map(|t| &t.kind),
                    Some(TokenKind::Colon | TokenKind::Eq)
                ));
        if is_plain_let {
            let mutable = self.eat(&TokenKind::Mut);
            let (name, _) = self.expect_ident("variable name")?;
            let ty = if self.eat(&TokenKind::Colon) {
                Some(self.parse_type_expr()?)
            } else {
                None
            };
            self.expect(&TokenKind::Eq, "`=`")?;
            let value = self.parse_expr(0)?;
            let span = start.merge(value.span);
            Ok(Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            })
        } else {
            let pattern = self.parse_pattern()?;
            self.expect(&TokenKind::Eq, "`=`")?;
            let value = self.parse_expr(0)?;
            if self.eat(&TokenKind::Else) {
                let else_body = self.parse_block()?;
                let span = start.merge(else_body.span);
                Ok(Stmt::LetElse {
                    pattern,
                    value,
                    else_body,
                    span,
                })
            } else {
                let span = start.merge(value.span);
                Ok(Stmt::LetPat {
                    pattern,
                    value,
                    span,
                })
            }
        }
    }

    fn parse_while_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.expect(&TokenKind::While, "`while`")?.span;
        if self.eat(&TokenKind::Let) {
            let pattern = self.parse_pattern()?;
            self.expect(&TokenKind::Eq, "`=`")?;
            let scrutinee = self.parse_expr(0)?;
            let body = self.parse_block()?;
            let span = start.merge(body.span);
            Ok(Stmt::WhileLet {
                pattern,
                scrutinee,
                body,
                span,
            })
        } else {
            let cond = self.parse_expr(0)?;
            let body = self.parse_block()?;
            let span = start.merge(body.span);
            Ok(Stmt::While { cond, body, span })
        }
    }

    fn parse_for_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.expect(&TokenKind::For, "`for`")?.span;
        let (var, var_span) = self.expect_ident("loop variable")?;
        self.expect(&TokenKind::In, "`in`")?;
        let first = self.parse_expr(0)?;
        let iter = if self.eat(&TokenKind::DotDotLt) {
            let end = self.parse_expr(0)?;
            ForIter::Range {
                start: first,
                end,
                inclusive: false,
            }
        } else if self.eat(&TokenKind::DotDotEq) {
            let end = self.parse_expr(0)?;
            ForIter::Range {
                start: first,
                end,
                inclusive: true,
            }
        } else if self.check(&TokenKind::DotDot) {
            return Err(Diagnostic::new(
                "use `..<` for exclusive ranges or `..=` for inclusive ranges",
                self.peek().span,
            ));
        } else {
            ForIter::Collection(first)
        };
        let body = self.parse_block()?;
        let span = start.merge(body.span);
        Ok(Stmt::For {
            var,
            var_span,
            iter,
            body,
            span,
        })
    }

    fn parse_defer_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.expect(&TokenKind::Defer, "`defer`")?.span;
        let expr = self.parse_expr(0)?;
        let span = start.merge(expr.span);
        Ok(Stmt::Defer { expr, span })
    }

    fn infix_bp(&self, tok: &Token) -> Option<(u8, u8)> {
        match tok.kind {
            TokenKind::Pipe => Some((1, 2)),
            TokenKind::OrOr => Some((3, 4)),
            TokenKind::AndAnd => Some((5, 6)),
            TokenKind::EqEq | TokenKind::NotEq => Some((7, 8)),
            TokenKind::Lt | TokenKind::LtEq | TokenKind::Gt | TokenKind::GtEq => Some((9, 10)),
            TokenKind::Concat => Some((19, 20)),
            TokenKind::Plus => Some((21, 22)),
            TokenKind::Minus => {
                if tok.newline_before {
                    None
                } else {
                    Some((21, 22))
                }
            }
            TokenKind::Star | TokenKind::Slash | TokenKind::Percent => Some((23, 24)),
            _ => None,
        }
    }

    fn parse_expr(&mut self, min_bp: u8) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_prefix_and_postfix()?;

        loop {
            let tok = self.peek().clone();
            let Some((l_bp, r_bp)) = self.infix_bp(&tok) else {
                break;
            };
            if l_bp < min_bp {
                break;
            }
            self.advance();

            if tok.kind == TokenKind::Pipe {
                let rhs = self.parse_expr(r_bp)?;
                let span = lhs.span.merge(rhs.span);
                lhs = match rhs.kind {
                    ExprKind::Call { callee, mut args } => {
                        args.insert(
                            0,
                            CallArg {
                                label: None,
                                value: lhs,
                            },
                        );
                        Expr {
                            kind: ExprKind::Call { callee, args },
                            span,
                        }
                    }
                    ExprKind::Constructor {
                        module,
                        name,
                        mut args,
                    } => {
                        args.insert(
                            0,
                            ConstructorArg {
                                label: None,
                                value: lhs,
                            },
                        );
                        Expr {
                            kind: ExprKind::Constructor { module, name, args },
                            span,
                        }
                    }
                    ExprKind::Var(_) | ExprKind::FieldAccess { .. } => Expr {
                        kind: ExprKind::Call {
                            callee: Box::new(rhs),
                            args: vec![CallArg {
                                label: None,
                                value: lhs,
                            }],
                        },
                        span,
                    },
                    _ => {
                        return Err(Diagnostic::new(
                            "right-hand side of `|>` must be a function or call",
                            rhs.span,
                        ));
                    }
                };
                continue;
            }

            let op = match tok.kind {
                TokenKind::OrOr => BinaryOp::Or,
                TokenKind::AndAnd => BinaryOp::And,
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::NotEq => BinaryOp::NotEq,
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::LtEq => BinaryOp::LtEq,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::GtEq => BinaryOp::GtEq,
                TokenKind::Concat => BinaryOp::Concat,
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Mod,
                _ => unreachable!(),
            };
            let rhs = self.parse_expr(r_bp)?;
            let span = lhs.span.merge(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            };
        }

        Ok(lhs)
    }

    fn parse_prefix_and_postfix(&mut self) -> Result<Expr, Diagnostic> {
        let tok = self.peek().clone();
        let mut expr = match tok.kind {
            TokenKind::Minus => {
                self.advance();
                let inner = self.parse_expr(25)?;
                let span = tok.span.merge(inner.span);
                Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(inner),
                    },
                    span,
                }
            }
            TokenKind::Bang => {
                self.advance();
                let inner = self.parse_expr(25)?;
                let span = tok.span.merge(inner.span);
                Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(inner),
                    },
                    span,
                }
            }
            TokenKind::Amp => {
                self.advance();
                let inner = self.parse_expr(25)?;
                let span = tok.span.merge(inner.span);
                Expr {
                    kind: ExprKind::Borrow {
                        mutable: false,
                        inner: Box::new(inner),
                    },
                    span,
                }
            }
            TokenKind::Mut => {
                self.advance();
                let inner = self.parse_expr(25)?;
                let span = tok.span.merge(inner.span);
                Expr {
                    kind: ExprKind::Borrow {
                        mutable: true,
                        inner: Box::new(inner),
                    },
                    span,
                }
            }
            _ => self.parse_primary()?,
        };

        loop {
            if self.eat(&TokenKind::Dot) {
                let next = self.peek().clone();
                match next.kind {
                    TokenKind::Ident(field) => {
                        self.advance();
                        let span = expr.span.merge(next.span);
                        expr = Expr {
                            kind: ExprKind::FieldAccess {
                                target: Box::new(expr),
                                field,
                            },
                            span,
                        };
                        if !self.peek().newline_before && self.check(&TokenKind::LBrace) {
                            let is_thread_scope = match &expr.kind {
                                ExprKind::FieldAccess { target, field } if field == "scope" => {
                                    matches!(&target.kind, ExprKind::Var(m) if m == "thread")
                                }
                                _ => false,
                            };
                            if is_thread_scope {
                                let body = self.parse_block()?;
                                let full_span = expr.span.merge(body.span);
                                expr = Expr {
                                    kind: ExprKind::ThreadScope(body),
                                    span: full_span,
                                };
                            }
                        }
                    }
                    TokenKind::UpperIdent(ctor) => {
                        self.advance();
                        let span = expr.span.merge(next.span);
                        if let ExprKind::Var(mod_name) = expr.kind {
                            expr = Expr {
                                kind: ExprKind::Constructor {
                                    module: Some(mod_name),
                                    name: ctor,
                                    args: Vec::new(),
                                },
                                span,
                            };
                        } else {
                            return Err(Diagnostic::new(
                                "qualified constructor requires a package identifier",
                                next.span,
                            ));
                        }
                    }
                    other => {
                        return Err(Diagnostic::new(
                            format!("expected field, function, or constructor name after `.`, found {:?}", other),
                            next.span,
                        ));
                    }
                }
            } else if !self.peek().newline_before && self.eat(&TokenKind::LParen) {
                let is_ctor = matches!(
                    &expr.kind,
                    ExprKind::Constructor { args, .. } if args.is_empty()
                );
                if is_ctor {
                    let args = self.parse_ctor_arg_list()?;
                    let end = self.prev_span();
                    let span = expr.span.merge(end);
                    let ExprKind::Constructor { module, name, .. } = expr.kind else {
                        unreachable!();
                    };
                    expr = Expr {
                        kind: ExprKind::Constructor { module, name, args },
                        span,
                    };
                } else {
                    let args = self.parse_arg_list()?;
                    let end = self.prev_span();
                    let span = expr.span.merge(end);
                    expr = Expr {
                        kind: ExprKind::Call {
                            callee: Box::new(expr),
                            args,
                        },
                        span,
                    };
                }
            } else if !self.peek().newline_before && self.eat(&TokenKind::LBracket) {
                let index = self.parse_expr(0)?;
                let end = self.expect(&TokenKind::RBracket, "`]`")?.span;
                let span = expr.span.merge(end);
                expr = Expr {
                    kind: ExprKind::Index {
                        target: Box::new(expr),
                        index: Box::new(index),
                    },
                    span,
                };
            } else if self.eat(&TokenKind::Question) {
                let end = self.prev_span();
                let span = expr.span.merge(end);
                expr = Expr {
                    kind: ExprKind::Try(Box::new(expr)),
                    span,
                };
            } else {
                break;
            }
        }

        Ok(expr)
    }

    fn parse_arg_list(&mut self) -> Result<Vec<CallArg>, Diagnostic> {
        let mut args = Vec::new();
        while !self.check(&TokenKind::RParen) {
            if matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::Colon))
            {
                let (label, label_span) = self.expect_ident("argument name")?;
                self.advance();
                let value = if self.check(&TokenKind::Comma) || self.check(&TokenKind::RParen) {
                    Expr {
                        kind: ExprKind::Var(label.clone()),
                        span: label_span,
                    }
                } else {
                    self.parse_expr(0)?
                };
                args.push(CallArg {
                    label: Some((label, label_span)),
                    value,
                });
            } else {
                let value = self.parse_expr(0)?;
                args.push(CallArg { label: None, value });
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)`")?;
        Ok(args)
    }

    fn parse_ctor_arg_list(&mut self) -> Result<Vec<ConstructorArg>, Diagnostic> {
        let mut args = Vec::new();
        while !self.check(&TokenKind::RParen) {
            if matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::Colon))
            {
                let (label, label_span) = self.expect_ident("field name")?;
                self.advance();
                let value = if self.check(&TokenKind::Comma) || self.check(&TokenKind::RParen) {
                    Expr {
                        kind: ExprKind::Var(label.clone()),
                        span: label_span,
                    }
                } else {
                    self.parse_expr(0)?
                };
                args.push(ConstructorArg {
                    label: Some((label, label_span)),
                    value,
                });
            } else {
                let value = self.parse_expr(0)?;
                args.push(ConstructorArg { label: None, value });
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)`")?;
        Ok(args)
    }

    fn parse_primary(&mut self) -> Result<Expr, Diagnostic> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::CharLit(b) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Int(b as u64, None),
                    span: tok.span,
                })
            }
            TokenKind::IntLit(v, suffix) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Int(v, suffix),
                    span: tok.span,
                })
            }
            TokenKind::FloatLit(v, suffix) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Float(v, suffix),
                    span: tok.span,
                })
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(true),
                    span: tok.span,
                })
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(false),
                    span: tok.span,
                })
            }
            TokenKind::Nil => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Nil,
                    span: tok.span,
                })
            }
            TokenKind::StringLit(s) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::String(s),
                    span: tok.span,
                })
            }
            TokenKind::StringInterp(parts) => {
                self.advance();
                let mut ast_parts = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        StringPart::Lit(s) => ast_parts.push(InterpPart::Lit(s)),
                        StringPart::Expr { src, offset } => {
                            let mut sub_tokens = lexer::lex(&src).map_err(|mut d| {
                                d.span.start += offset;
                                d.span.end += offset;
                                d
                            })?;
                            for t in &mut sub_tokens {
                                t.span.start += offset;
                                t.span.end += offset;
                            }
                            let mut sub = Parser::new(sub_tokens);
                            let e = sub.parse_expr(0)?;
                            if !sub.check(&TokenKind::Eof) {
                                return Err(Diagnostic::new(
                                    "unexpected token inside string interpolation",
                                    sub.peek().span,
                                ));
                            }
                            ast_parts.push(InterpPart::Expr(e));
                        }
                    }
                }
                Ok(Expr {
                    kind: ExprKind::StringInterp(ast_parts),
                    span: tok.span,
                })
            }
            TokenKind::Ident(name) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Var(name),
                    span: tok.span,
                })
            }
            TokenKind::UpperIdent(name) => {
                if name == "Fn"
                    && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::LParen))
                {
                    let start = self.advance().span;
                    let (params, ret_type, body) = self.parse_closure_rest()?;
                    let end = body.span;
                    Ok(Expr {
                        kind: ExprKind::OwnedClosure {
                            params,
                            ret_type,
                            body,
                        },
                        span: start.merge(end),
                    })
                } else {
                    self.advance();
                    Ok(Expr {
                        kind: ExprKind::Constructor {
                            module: None,
                            name,
                            args: Vec::new(),
                        },
                        span: tok.span,
                    })
                }
            }
            TokenKind::LParen => {
                self.advance();
                let mut inner = self.parse_expr(0)?;
                let end = self.expect(&TokenKind::RParen, "`)`")?.span;
                inner.span = tok.span.merge(end);
                Ok(inner)
            }
            TokenKind::LBracket => {
                self.advance();
                if self.check(&TokenKind::RBracket) {
                    return Err(Diagnostic::new(
                        "fixed-size array literal cannot be empty",
                        tok.span.merge(self.peek().span),
                    ));
                }
                let first = self.parse_expr(0)?;
                if self.eat(&TokenKind::Semicolon) {
                    let len = self.parse_array_len()?;
                    let end = self.expect(&TokenKind::RBracket, "`]`")?.span;
                    Ok(Expr {
                        kind: ExprKind::ArrayRepeat {
                            value: Box::new(first),
                            len,
                        },
                        span: tok.span.merge(end),
                    })
                } else {
                    let mut elems = vec![first];
                    while self.eat(&TokenKind::Comma) {
                        if self.check(&TokenKind::RBracket) {
                            break;
                        }
                        elems.push(self.parse_expr(0)?);
                    }
                    let end = self.expect(&TokenKind::RBracket, "`]`")?.span;
                    Ok(Expr {
                        kind: ExprKind::ArrayLit(elems),
                        span: tok.span.merge(end),
                    })
                }
            }
            TokenKind::LBrace => {
                let block = self.parse_block()?;
                let span = block.span;
                Ok(Expr {
                    kind: ExprKind::Block(block),
                    span,
                })
            }
            TokenKind::Spawn => {
                self.advance();
                let mut clone_vars: Vec<(String, Span)> = Vec::new();
                if matches!(&self.peek().kind, TokenKind::Ident(s) if s == "clone")
                    && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::LParen))
                {
                    let saved = self.pos;
                    self.advance();
                    self.advance();
                    let mut parsed_vars = Vec::new();
                    let mut ok = true;
                    while !self.check(&TokenKind::RParen) {
                        if let TokenKind::Ident(vname) = self.peek().kind.clone() {
                            let vspan = self.advance().span;
                            parsed_vars.push((vname, vspan));
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if ok && !parsed_vars.is_empty() && self.eat(&TokenKind::RParen) {
                        let next_starts_target = self.check(&TokenKind::LBrace)
                            || (!self.peek().newline_before
                                && matches!(
                                    self.peek().kind,
                                    TokenKind::Ident(_)
                                        | TokenKind::UpperIdent(_)
                                        | TokenKind::IntLit(..)
                                        | TokenKind::FloatLit(..)
                                        | TokenKind::True
                                        | TokenKind::False
                                        | TokenKind::StringLit(_)
                                        | TokenKind::CharLit(_)
                                        | TokenKind::Nil
                                        | TokenKind::LParen
                                        | TokenKind::LBracket
                                        | TokenKind::Spawn
                                        | TokenKind::Case
                                        | TokenKind::If
                                        | TokenKind::Fn
                                        | TokenKind::Amp
                                        | TokenKind::Mut
                                        | TokenKind::Minus
                                        | TokenKind::Bang
                                ));
                        if next_starts_target {
                            clone_vars = parsed_vars;
                        } else {
                            self.pos = saved;
                        }
                    } else {
                        self.pos = saved;
                    }
                }
                let block = if self.check(&TokenKind::LBrace) {
                    self.parse_block()?
                } else {
                    let expr = self.parse_prefix_and_postfix()?;
                    let espan = expr.span;
                    Block {
                        stmts: Vec::new(),
                        tail: Some(Box::new(expr)),
                        span: espan,
                    }
                };
                let span = tok.span.merge(block.span);
                let spawn_expr = Expr {
                    kind: ExprKind::Spawn(block),
                    span,
                };
                if clone_vars.is_empty() {
                    Ok(spawn_expr)
                } else {
                    let stmts = clone_vars
                        .into_iter()
                        .map(|(vname, vspan)| Stmt::Let {
                            name: vname.clone(),
                            mutable: false,
                            ty: None,
                            value: Expr {
                                kind: ExprKind::Call {
                                    callee: Box::new(Expr {
                                        kind: ExprKind::Var("clone".to_string()),
                                        span: vspan,
                                    }),
                                    args: vec![CallArg {
                                        label: None,
                                        value: Expr {
                                            kind: ExprKind::Borrow {
                                                mutable: false,
                                                inner: Box::new(Expr {
                                                    kind: ExprKind::Var(vname),
                                                    span: vspan,
                                                }),
                                            },
                                            span: vspan,
                                        },
                                    }],
                                },
                                span: vspan,
                            },
                            span: vspan,
                        })
                        .collect();
                    Ok(Expr {
                        kind: ExprKind::Block(Block {
                            stmts,
                            tail: Some(Box::new(spawn_expr)),
                            span,
                        }),
                        span,
                    })
                }
            }
            TokenKind::Break => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Break,
                    span: tok.span,
                })
            }
            TokenKind::Continue => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Continue,
                    span: tok.span,
                })
            }
            TokenKind::Return => {
                self.advance();
                let value = if self.check(&TokenKind::RBrace)
                    || self.check(&TokenKind::Comma)
                    || self.check(&TokenKind::RParen)
                    || self.check(&TokenKind::Else)
                    || self.check(&TokenKind::Eof)
                    || self.peek().newline_before
                {
                    None
                } else {
                    Some(Box::new(self.parse_expr(0)?))
                };
                let end = value.as_ref().map(|e| e.span).unwrap_or(tok.span);
                Ok(Expr {
                    kind: ExprKind::Return(value),
                    span: tok.span.merge(end),
                })
            }
            TokenKind::Case => self.parse_case_expr(),
            TokenKind::If => self.parse_if_expr(),
            TokenKind::Fn => self.parse_closure_expr(),
            other => Err(Diagnostic::new(
                format!("unexpected token {:?} in expression", other),
                tok.span,
            )),
        }
    }

    fn parse_closure_expr(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.expect(&TokenKind::Fn, "`fn`")?.span;
        let (params, ret_type, body) = self.parse_closure_rest()?;
        let end = body.span;
        Ok(Expr {
            kind: ExprKind::Closure {
                params,
                ret_type,
                body,
            },
            span: start.merge(end),
        })
    }

    fn parse_fn_type_sig(&mut self) -> Result<(Vec<(ParamMode, TypeExpr)>, Box<TypeExpr>, Span), Diagnostic> {
        self.expect(&TokenKind::LParen, "`(`")?;
        let mut params = Vec::new();
        while !self.check(&TokenKind::RParen) {
            let mode = if self.eat(&TokenKind::Amp) {
                ParamMode::Ref
            } else if self.eat(&TokenKind::Mut) {
                ParamMode::Mut
            } else {
                ParamMode::Owned
            };
            let pty = self.parse_type_expr()?;
            params.push((mode, pty));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let rparen = self.expect(&TokenKind::RParen, "`)`")?.span;
        let (ret, end) = if self.eat(&TokenKind::Arrow) {
            let rty = self.parse_type_expr()?;
            let rspan = rty.span;
            (rty, rspan)
        } else {
            (
                TypeExpr {
                    module: None,
                    name: "Nil".to_string(),
                    args: Vec::new(),
                    array_len: None,
                    fn_sig: None,
                    span: rparen,
                },
                rparen,
            )
        };
        Ok((params, Box::new(ret), end))
    }

    fn parse_closure_rest(&mut self) -> Result<(Vec<ClosureParam>, Option<TypeExpr>, Block), Diagnostic> {
        self.expect(&TokenKind::LParen, "`(`")?;
        let mut params = Vec::new();
        let mut extra_stmts = Vec::new();
        while !self.check(&TokenKind::RParen) {
            let is_pat = matches!(self.peek().kind, TokenKind::UpperIdent(_))
                || (matches!(self.peek().kind, TokenKind::Ident(_))
                    && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::Dot)));
            if is_pat {
                let pattern = self.parse_pattern()?;
                let pstart = pattern.span;
                let (mode, ty, pspan) = if self.eat(&TokenKind::Colon) {
                    let m = if self.eat(&TokenKind::Amp) {
                        ParamMode::Ref
                    } else if self.eat(&TokenKind::Mut) {
                        return Err(Diagnostic::new(
                            "cannot destructure a `mut` parameter directly; bind a variable name and mutate its fields instead",
                            self.prev_span(),
                        ));
                    } else {
                        ParamMode::Owned
                    };
                    let t = self.parse_type_expr()?;
                    let sp = pstart.merge(t.span);
                    (Some(m), Some(t), sp)
                } else {
                    (None, None, pstart)
                };
                let synth_name = format!("__destruct_param_{}", params.len());
                params.push(ClosureParam {
                    name: synth_name.clone(),
                    mode,
                    ty,
                    span: pspan,
                });
                let rhs = if mode == Some(ParamMode::Ref) {
                    Expr {
                        kind: ExprKind::Borrow {
                            mutable: false,
                            inner: Box::new(Expr {
                                kind: ExprKind::Var(synth_name),
                                span: pspan,
                            }),
                        },
                        span: pspan,
                    }
                } else {
                    Expr {
                        kind: ExprKind::Var(synth_name),
                        span: pspan,
                    }
                };
                extra_stmts.push(Stmt::LetPat {
                    pattern,
                    value: rhs,
                    span: pspan,
                });
            } else {
                let (pname, pstart) = self.expect_ident("closure parameter name")?;
                let (mode, ty, pspan) = if self.eat(&TokenKind::Colon) {
                    let m = if self.eat(&TokenKind::Amp) {
                        ParamMode::Ref
                    } else if self.eat(&TokenKind::Mut) {
                        ParamMode::Mut
                    } else {
                        ParamMode::Owned
                    };
                    let t = self.parse_type_expr()?;
                    let sp = pstart.merge(t.span);
                    (Some(m), Some(t), sp)
                } else {
                    (None, None, pstart)
                };
                params.push(ClosureParam {
                    name: pname,
                    mode,
                    ty,
                    span: pspan,
                });
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)`")?;
        let ret_type = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let mut body = self.parse_block()?;
        if !extra_stmts.is_empty() {
            extra_stmts.append(&mut body.stmts);
            body.stmts = extra_stmts;
        }
        Ok((params, ret_type, body))
    }

    fn parse_if_expr(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.expect(&TokenKind::If, "`if`")?.span;
        let cond = self.parse_expr(0)?;
        let then_branch = self.parse_block()?;
        let mut end = then_branch.span;
        let else_branch = if self.eat(&TokenKind::Else) {
            if self.check(&TokenKind::If) {
                let nested = self.parse_if_expr()?;
                end = nested.span;
                Some(Box::new(nested))
            } else {
                let else_block = self.parse_block()?;
                let bspan = else_block.span;
                end = bspan;
                Some(Box::new(Expr {
                    kind: ExprKind::Block(else_block),
                    span: bspan,
                }))
            }
        } else {
            None
        };
        Ok(Expr {
            kind: ExprKind::If {
                cond: Box::new(cond),
                then_branch,
                else_branch,
            },
            span: start.merge(end),
        })
    }

    fn parse_case_expr(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.expect(&TokenKind::Case, "`case`")?.span;
        let scrutinee = self.parse_expr(0)?;
        self.expect(&TokenKind::LBrace, "`{`")?;

        let mut arms = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            let pattern = self.parse_pattern()?;
            let astart = pattern.span;
            self.expect(&TokenKind::Arrow, "`->`")?;
            let body = self.parse_expr(0)?;
            let body = match self.try_finish_assign(body)? {
                Ok(stmt) => {
                    let sspan = match &stmt {
                        Stmt::Assign { span, .. } => *span,
                        _ => unreachable!(),
                    };
                    Expr {
                        kind: ExprKind::Block(Block {
                            stmts: vec![stmt],
                            tail: None,
                            span: sspan,
                        }),
                        span: sspan,
                    }
                }
                Err(expr) => expr,
            };
            let aspan = astart.merge(body.span);
            arms.push(CaseArm {
                pattern,
                body,
                span: aspan,
            });
            self.eat(&TokenKind::Comma);
        }
        let end = self.expect(&TokenKind::RBrace, "`}`")?.span;

        Ok(Expr {
            kind: ExprKind::Case {
                scrutinee: Box::new(scrutinee),
                arms,
            },
            span: start.merge(end),
        })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        let first = self.parse_pattern_range()?;
        if !self.check(&TokenKind::Bar) {
            return Ok(first);
        }
        let start = first.span;
        let mut alts = vec![first];
        while self.eat(&TokenKind::Bar) {
            alts.push(self.parse_pattern_range()?);
        }
        let end = alts.last().unwrap().span;
        Ok(Pattern {
            kind: PatternKind::Or(alts),
            span: start.merge(end),
        })
    }

    fn parse_pattern_range(&mut self) -> Result<Pattern, Diagnostic> {
        let atom = self.parse_pattern_atom()?;
        if self.eat(&TokenKind::DotDotLt) {
            let end = self.parse_pattern_atom()?;
            let span = atom.span.merge(end.span);
            Ok(Pattern {
                kind: PatternKind::Range {
                    start: Box::new(atom),
                    end: Box::new(end),
                    inclusive: false,
                },
                span,
            })
        } else if self.eat(&TokenKind::DotDotEq) {
            let end = self.parse_pattern_atom()?;
            let span = atom.span.merge(end.span);
            Ok(Pattern {
                kind: PatternKind::Range {
                    start: Box::new(atom),
                    end: Box::new(end),
                    inclusive: true,
                },
                span,
            })
        } else if self.check(&TokenKind::DotDot) {
            Err(Diagnostic::new(
                "use `..<` for exclusive range patterns or `..=` for inclusive range patterns",
                self.peek().span,
            ))
        } else {
            Ok(atom)
        }
    }

    fn parse_pattern_atom(&mut self) -> Result<Pattern, Diagnostic> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(ref s) if s == "_" => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Wildcard,
                    span: tok.span,
                })
            }
            TokenKind::Ident(s) => {
                self.advance();
                if self.eat(&TokenKind::Dot) {
                    let next = self.peek().clone();
                    match next.kind {
                        TokenKind::UpperIdent(ctor) => {
                            self.advance();
                            let mut args = Vec::new();
                            let mut has_rest = false;
                            let mut end = next.span;
                            if !self.peek().newline_before && self.eat(&TokenKind::LParen) {
                                (args, has_rest, end) = self.parse_ctor_pattern_args()?;
                            }
                            Ok(Pattern {
                                kind: PatternKind::Constructor {
                                    module: Some(s),
                                    name: ctor,
                                    args,
                                    has_rest,
                                },
                                span: tok.span.merge(end),
                            })
                        }
                        TokenKind::Ident(cname) => {
                            self.advance();
                            Ok(Pattern {
                                kind: PatternKind::Const {
                                    module: Some(s),
                                    name: cname,
                                },
                                span: tok.span.merge(next.span),
                            })
                        }
                        other => Err(Diagnostic::new(
                            format!(
                                "expected constructor or constant name after `.`, found {:?}",
                                other
                            ),
                            next.span,
                        )),
                    }
                } else {
                    Ok(Pattern {
                        kind: PatternKind::Var(s),
                        span: tok.span,
                    })
                }
            }
            TokenKind::CharLit(b) => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Int(b as i128, None),
                    span: tok.span,
                })
            }
            TokenKind::IntLit(v, suffix) => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Int(v as i128, suffix),
                    span: tok.span,
                })
            }
            TokenKind::Minus => {
                self.advance();
                let next = self.peek().clone();
                if let TokenKind::IntLit(v, suffix) = next.kind {
                    self.advance();
                    if matches!(
                        suffix,
                        Some(IntSuffix::U8 | IntSuffix::U16 | IntSuffix::U32 | IntSuffix::U64)
                    ) {
                        return Err(Diagnostic::new(
                            "cannot negate unsigned integer literal in pattern",
                            tok.span.merge(next.span),
                        ));
                    }
                    Ok(Pattern {
                        kind: PatternKind::Int(-(v as i128), suffix),
                        span: tok.span.merge(next.span),
                    })
                } else {
                    Err(Diagnostic::new(
                        "expected integer literal after `-` in pattern",
                        next.span,
                    ))
                }
            }
            TokenKind::True => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Bool(true),
                    span: tok.span,
                })
            }
            TokenKind::False => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Bool(false),
                    span: tok.span,
                })
            }
            TokenKind::Nil => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Nil,
                    span: tok.span,
                })
            }
            TokenKind::UpperIdent(name) => {
                self.advance();
                let mut args = Vec::new();
                let mut has_rest = false;
                let mut end = tok.span;
                if !self.peek().newline_before && self.eat(&TokenKind::LParen) {
                    (args, has_rest, end) = self.parse_ctor_pattern_args()?;
                }
                Ok(Pattern {
                    kind: PatternKind::Constructor {
                        module: None,
                        name,
                        args,
                        has_rest,
                    },
                    span: tok.span.merge(end),
                })
            }
            other => Err(Diagnostic::new(
                format!("unexpected token {:?} in pattern", other),
                tok.span,
            )),
        }
    }

    fn parse_ctor_pattern_args(&mut self) -> Result<(Vec<PatternArg>, bool, Span), Diagnostic> {
        let mut args = Vec::new();
        let mut has_rest = false;
        while !self.check(&TokenKind::RParen) {
            if self.eat(&TokenKind::DotDot) {
                has_rest = true;
                self.eat(&TokenKind::Comma);
                if !self.check(&TokenKind::RParen) {
                    return Err(Diagnostic::new(
                        "`..` must be the last element in a constructor pattern",
                        self.peek().span,
                    ));
                }
                break;
            }
            if matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(self.peek_next().map(|t| &t.kind), Some(TokenKind::Colon))
            {
                let (label, label_span) = self.expect_ident("field name")?;
                self.advance();
                let pattern = if self.check(&TokenKind::Comma) || self.check(&TokenKind::RParen) {
                    Pattern {
                        kind: PatternKind::Var(label.clone()),
                        span: label_span,
                    }
                } else {
                    self.parse_pattern()?
                };
                args.push(PatternArg {
                    label: Some((label, label_span)),
                    pattern,
                });
            } else {
                let pattern = self.parse_pattern()?;
                args.push(PatternArg {
                    label: None,
                    pattern,
                });
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(&TokenKind::RParen, "`)`")?.span;
        Ok((args, has_rest, end))
    }
}

fn expr_to_assign_target(expr: Expr) -> Result<AssignTarget, Diagnostic> {
    let span = expr.span;
    let mut rev_steps = Vec::new();
    let mut cur = expr;
    loop {
        match cur.kind {
            ExprKind::Var(root) => {
                rev_steps.reverse();
                return Ok(AssignTarget {
                    root,
                    steps: rev_steps,
                    span,
                });
            }
            ExprKind::FieldAccess { target, field } => {
                rev_steps.push(PlaceStep::Field(field));
                cur = *target;
            }
            ExprKind::Index { target, index } => {
                rev_steps.push(PlaceStep::Index(*index));
                cur = *target;
            }
            _ => {
                return Err(Diagnostic::new(
                    "invalid assignment target; expected a variable, record field, or container element",
                    span,
                ));
            }
        }
    }
}
