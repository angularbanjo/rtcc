use crate::ast::*;
use crate::diagnostics::{Diagnostic, Span};
use crate::lexer::{Token, TokenKind};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    diagnostics: Vec<Diagnostic>,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            diagnostics: Vec::new(),
        }
    }

    pub fn parse(mut self) -> (Program, Vec<Diagnostic>) {
        let mut decls = Vec::new();
        while !self.at_eof() {
            match self.parse_decl() {
                Some(decl) => decls.push(decl),
                None => {
                    // Error recovery: skip token
                    if !self.at_eof() {
                        self.advance();
                    }
                }
            }
        }
        (Program { decls }, self.diagnostics)
    }

    // ── Helpers ──────────────────────────────────────────────

    fn peek(&self) -> &TokenKind {
        self.tokens
            .get(self.pos)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    fn peek_next(&self) -> &TokenKind {
        self.tokens
            .get(self.pos + 1)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    /// True if the next token names a context type (Download/File/Peer/Tracker),
    /// used to tell a receiver param (`dl: Download`) from a value param.
    fn peek_is_context_type(&self) -> bool {
        matches!(self.peek(), TokenKind::Ident(n)
            if matches!(n.as_str(), "Download" | "File" | "Peer" | "Tracker"))
    }

    fn peek_span(&self) -> Span {
        self.tokens
            .get(self.pos)
            .map(|t| t.span)
            .unwrap_or(Span::new(0, 0))
    }

    fn at_eof(&self) -> bool {
        matches!(self.peek(), TokenKind::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn check(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(self.peek()) == std::mem::discriminant(kind)
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind) -> Token {
        if self.check(kind) {
            self.advance()
        } else {
            let span = self.peek_span();
            self.diagnostics.push(Diagnostic::error(
                format!("expected `{kind}`, found `{}`", self.peek()),
                span,
            ));
            // Return a dummy token
            Token {
                kind: kind.clone(),
                span,
            }
        }
    }

    fn expect_ident(&mut self) -> (String, Span) {
        if let TokenKind::Ident(_) = self.peek() {
            let tok = self.advance();
            if let TokenKind::Ident(name) = tok.kind {
                (name, tok.span)
            } else {
                unreachable!()
            }
        } else {
            let span = self.peek_span();
            self.diagnostics.push(Diagnostic::error(
                format!("expected identifier, found `{}`", self.peek()),
                span,
            ));
            ("__error__".to_string(), span)
        }
    }

    fn expect_string(&mut self) -> (String, Span) {
        if let TokenKind::Str(_) = self.peek() {
            let tok = self.advance();
            if let TokenKind::Str(s) = tok.kind {
                (s, tok.span)
            } else {
                unreachable!()
            }
        } else {
            let span = self.peek_span();
            self.diagnostics.push(Diagnostic::error(
                format!("expected string literal, found `{}`", self.peek()),
                span,
            ));
            (String::new(), span)
        }
    }

    fn expect_int(&mut self) -> (i64, Span) {
        if let TokenKind::Int(_) = self.peek() {
            let tok = self.advance();
            if let TokenKind::Int(n) = tok.kind {
                (n, tok.span)
            } else {
                unreachable!()
            }
        } else {
            let span = self.peek_span();
            self.diagnostics.push(Diagnostic::error(
                format!("expected integer literal, found `{}`", self.peek()),
                span,
            ));
            (0, span)
        }
    }

    // ── Type Parsing ─────────────────────────────────────────

    fn parse_type(&mut self) -> Type {
        if self.eat(&TokenKind::LParen) {
            // Tuple type: (T, T, ...)
            let mut types = vec![self.parse_type()];
            while self.eat(&TokenKind::Comma) {
                types.push(self.parse_type());
            }
            self.expect(&TokenKind::RParen);
            if types.len() == 1 {
                types.into_iter().next().unwrap()
            } else {
                Type::Tuple(types)
            }
        } else {
            let (name, span) = self.expect_ident();
            match name.as_str() {
                "value" => Type::Value,
                "bool" => Type::Bool,
                "string" => Type::String,
                "list" => Type::List,
                "void" => Type::Void,
                _ => {
                    self.diagnostics.push(Diagnostic::error(
                        format!("unknown type `{name}`"),
                        span,
                    ));
                    Type::Void
                }
            }
        }
    }

    fn parse_context_type(&mut self) -> ContextType {
        let (name, span) = self.expect_ident();
        match name.as_str() {
            "Download" => ContextType::Download,
            "File" => ContextType::File,
            "Peer" => ContextType::Peer,
            "Tracker" => ContextType::Tracker,
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    format!("unknown context type `{name}`, expected Download, File, Peer, or Tracker"),
                    span,
                ));
                ContextType::Download
            }
        }
    }

    // ── Declaration Parsing ──────────────────────────────────

    fn parse_decl(&mut self) -> Option<Decl> {
        // Collect attributes
        let mut attrs = Vec::new();
        while matches!(self.peek(), TokenKind::Hash) {
            attrs.push(self.parse_attribute());
        }

        let is_private = self.eat(&TokenKind::Priv);
        let start = self.peek_span();

        // Attributes are only meaningful on `fn` (schedule/on) and `let`
        // (static/rlookup); reject them anywhere else.
        if !attrs.is_empty()
            && !matches!(self.peek(), TokenKind::Fn | TokenKind::Let)
        {
            self.diagnostics.push(Diagnostic::error(
                "attributes are only valid on functions and variables",
                attrs[0].span,
            ));
        }

        match self.peek() {
            TokenKind::Const => Some(self.parse_const(is_private, start)),
            TokenKind::Let => {
                let var_attrs = self.lower_var_attrs(attrs);
                Some(self.parse_let(is_private, var_attrs, start))
            }
            TokenKind::Fn => {
                let fn_attrs = self.lower_fn_attrs(attrs);
                Some(self.parse_fn(is_private, fn_attrs, start))
            }
            TokenKind::Import => {
                if is_private {
                    self.diagnostics.push(Diagnostic::error(
                        "`priv` cannot be used with imports",
                        start,
                    ));
                }
                Some(self.parse_import(start))
            }
            TokenKind::Raw => {
                if is_private {
                    self.diagnostics.push(Diagnostic::error(
                        "`priv` cannot be used with raw blocks",
                        start,
                    ));
                }
                Some(self.parse_raw(start))
            }
            TokenKind::Ident(_) => {
                if is_private {
                    self.diagnostics.push(Diagnostic::error(
                        "`priv` cannot be used with bare calls",
                        start,
                    ));
                }
                Some(self.parse_bare_call(start))
            }
            TokenKind::Eof => None,
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    format!("unexpected token `{}` at top level", self.peek()),
                    self.peek_span(),
                ));
                None
            }
        }
    }

    /// Parse `#[ name ( args )? ]` into a generic attribute. Interpretation into
    /// a `FnAttr` (schedule/on) or value `Attr` (static/rlookup) happens later,
    /// once we know which kind of declaration the attribute decorates.
    fn parse_attribute(&mut self) -> RawAttr {
        let start = self.peek_span();
        self.expect(&TokenKind::Hash);
        self.expect(&TokenKind::LBracket);
        let (name, _) = self.expect_ident();

        let mut args = Vec::new();
        if self.eat(&TokenKind::LParen) {
            while !self.check(&TokenKind::RParen) && !self.at_eof() {
                args.push(self.parse_attr_arg());
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RParen);
        }

        self.expect(&TokenKind::RBracket);
        RawAttr {
            name,
            args,
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_attr_arg(&mut self) -> RawAttrArg {
        // Named (`key = value`) is an identifier immediately followed by `=`.
        if matches!(self.peek(), TokenKind::Ident(_))
            && matches!(self.peek_next(), TokenKind::Eq)
        {
            let (key, _) = self.expect_ident();
            self.expect(&TokenKind::Eq);
            let value = self.parse_attr_value();
            RawAttrArg::Named { key, value }
        } else {
            RawAttrArg::Positional(self.parse_attr_value())
        }
    }

    fn parse_attr_value(&mut self) -> RawValue {
        match self.peek() {
            TokenKind::Str(_) => RawValue::Str(self.expect_string().0),
            TokenKind::Int(_) => RawValue::Int(self.expect_int().0),
            TokenKind::Ident(_) => RawValue::Ident(self.expect_ident().0),
            _ => {
                let span = self.peek_span();
                self.diagnostics.push(Diagnostic::error(
                    format!("expected an attribute value, found `{}`", self.peek()),
                    span,
                ));
                RawValue::Ident("__error__".to_string())
            }
        }
    }

    fn lower_var_attrs(&mut self, raws: Vec<RawAttr>) -> Vec<Attr> {
        let mut out = Vec::new();
        for raw in raws {
            if !raw.args.is_empty() {
                self.diagnostics.push(Diagnostic::error(
                    format!("attribute `{}` does not take arguments", raw.name),
                    raw.span,
                ));
            }
            match raw.name.as_str() {
                "static" => out.push(Attr::Static),
                "rlookup" => out.push(Attr::Rlookup),
                _ => self.diagnostics.push(Diagnostic::error(
                    format!("unknown attribute `{}`", raw.name),
                    raw.span,
                )),
            }
        }
        out
    }

    fn lower_fn_attrs(&mut self, raws: Vec<RawAttr>) -> Vec<FnAttr> {
        let mut out = Vec::new();
        for raw in raws {
            let lowered = match raw.name.as_str() {
                "schedule" => self.lower_schedule_attr(&raw),
                "on" => self.lower_on_attr(&raw),
                _ => {
                    self.diagnostics.push(Diagnostic::error(
                        format!("unknown attribute `{}`", raw.name),
                        raw.span,
                    ));
                    None
                }
            };
            if let Some(attr) = lowered {
                out.push(attr);
            }
        }
        out
    }

    fn lower_schedule_attr(&mut self, raw: &RawAttr) -> Option<FnAttr> {
        let mut name = None;
        let mut delay = None;
        let mut interval = None;
        for arg in &raw.args {
            match arg {
                RawAttrArg::Positional(RawValue::Str(s)) => {
                    if name.is_some() {
                        self.diagnostics.push(Diagnostic::error(
                            "duplicate schedule name",
                            raw.span,
                        ));
                    }
                    name = Some(s.clone());
                }
                RawAttrArg::Named { key, value } => match (key.as_str(), value) {
                    ("delay", RawValue::Int(n)) => delay = Some(*n as u64),
                    ("interval", RawValue::Int(n)) => interval = Some(*n as u64),
                    ("delay", _) | ("interval", _) => self.diagnostics.push(
                        Diagnostic::error(format!("`{key}` must be an integer"), raw.span),
                    ),
                    _ => self.diagnostics.push(Diagnostic::error(
                        format!("unknown `schedule` argument `{key}`"),
                        raw.span,
                    )),
                },
                _ => self.diagnostics.push(Diagnostic::error(
                    "invalid `schedule` argument",
                    raw.span,
                )),
            }
        }
        let delay = match delay {
            Some(d) => d,
            None => {
                self.diagnostics.push(Diagnostic::error(
                    "`schedule` requires `delay = N`",
                    raw.span,
                ));
                0
            }
        };
        let interval = match interval {
            Some(i) => i,
            None => {
                self.diagnostics.push(Diagnostic::error(
                    "`schedule` requires `interval = N`",
                    raw.span,
                ));
                0
            }
        };
        Some(FnAttr {
            kind: FnAttrKind::Schedule {
                name,
                delay,
                interval,
            },
            span: raw.span,
        })
    }

    fn lower_on_attr(&mut self, raw: &RawAttr) -> Option<FnAttr> {
        let mut event = None;
        let mut key = None;
        for arg in &raw.args {
            match arg {
                RawAttrArg::Positional(RawValue::Ident(s)) => {
                    if event.is_some() {
                        self.diagnostics.push(Diagnostic::error(
                            "duplicate event in `on`",
                            raw.span,
                        ));
                    }
                    event = Some(s.clone());
                }
                RawAttrArg::Named {
                    key: k,
                    value: RawValue::Str(s),
                } if k == "key" => key = Some(s.clone()),
                RawAttrArg::Named { key: k, .. } => self.diagnostics.push(
                    Diagnostic::error(format!("unknown `on` argument `{k}`"), raw.span),
                ),
                _ => self.diagnostics.push(Diagnostic::error(
                    "expected an event path like `event.download.finished`",
                    raw.span,
                )),
            }
        }
        let event = match event {
            Some(e) => e,
            None => {
                self.diagnostics.push(Diagnostic::error(
                    "`on` requires an event, e.g. `#[on(event.download.finished)]`",
                    raw.span,
                ));
                return None;
            }
        };
        Some(FnAttr {
            kind: FnAttrKind::On { event, key },
            span: raw.span,
        })
    }

    fn parse_const(&mut self, is_private: bool, start: Span) -> Decl {
        self.expect(&TokenKind::Const);
        let (name, _) = self.expect_ident();
        self.expect(&TokenKind::Colon);
        let ty = self.parse_type();
        self.expect(&TokenKind::Eq);
        let value = self.parse_expr();
        self.expect(&TokenKind::Semi);
        Decl {
            kind: DeclKind::Const {
                name,
                ty,
                value,
                is_private,
            },
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_let(&mut self, is_private: bool, attrs: Vec<Attr>, start: Span) -> Decl {
        self.expect(&TokenKind::Let);
        let (name, _) = self.expect_ident();
        self.expect(&TokenKind::Colon);
        let ty = self.parse_type();
        self.expect(&TokenKind::Eq);
        let value = self.parse_expr();
        self.expect(&TokenKind::Semi);
        Decl {
            kind: DeclKind::Var {
                name,
                ty,
                value,
                is_private,
                attrs,
            },
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_fn(&mut self, is_private: bool, attrs: Vec<FnAttr>, start: Span) -> Decl {
        self.expect(&TokenKind::Fn);
        let (name, _) = self.expect_ident();
        self.expect(&TokenKind::LParen);

        let mut params = Vec::new();
        let mut receiver: Option<Receiver> = None;
        let mut first = true;

        while !self.check(&TokenKind::RParen) && !self.at_eof() {
            let pstart = self.peek_span();
            let (pname, _) = self.expect_ident();
            self.expect(&TokenKind::Colon);

            // A context-typed param (`dl: Download`) is the receiver, not a
            // value param; everything else is a normal value parameter.
            if self.peek_is_context_type() {
                let ctx = self.parse_context_type();
                let rspan = pstart.merge(self.prev_span());
                if !first {
                    self.diagnostics.push(Diagnostic::error(
                        "the receiver must be the first parameter",
                        rspan,
                    ));
                }
                if receiver.is_some() {
                    self.diagnostics.push(Diagnostic::error(
                        "a function may have at most one receiver",
                        rspan,
                    ));
                } else {
                    receiver = Some(Receiver {
                        name: pname,
                        ctx,
                        span: rspan,
                    });
                }
            } else {
                let pty = self.parse_type();
                params.push(Param {
                    name: pname,
                    ty: pty,
                    span: pstart.merge(self.prev_span()),
                });
            }

            first = false;
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }

        self.expect(&TokenKind::RParen);

        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type())
        } else {
            None
        };

        let body = self.parse_block();

        Decl {
            kind: DeclKind::Fn {
                name,
                attrs,
                params,
                receiver,
                ret,
                body,
                is_private,
            },
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_import(&mut self, start: Span) -> Decl {
        self.expect(&TokenKind::Import);
        let (path, _) = self.expect_string();
        self.expect(&TokenKind::Semi);
        Decl {
            kind: DeclKind::Import(path),
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_raw(&mut self, start: Span) -> Decl {
        self.expect(&TokenKind::Raw);
        self.expect(&TokenKind::LBrace);
        // Consume tokens until matching RBrace, collecting them as raw text
        let mut depth = 1;
        let content_start = self.peek_span().start;
        let mut content_end = content_start;
        while depth > 0 && !self.at_eof() {
            match self.peek() {
                TokenKind::LBrace => {
                    depth += 1;
                    content_end = self.peek_span().end;
                    self.advance();
                }
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth > 0 {
                        content_end = self.peek_span().end;
                        self.advance();
                    }
                }
                _ => {
                    content_end = self.peek_span().end;
                    self.advance();
                }
            }
        }
        // Note: raw blocks are approximate since the lexer already tokenized the content.
        // For a production compiler, the lexer would handle raw blocks specially.
        self.expect(&TokenKind::RBrace);
        Decl {
            kind: DeclKind::Raw("".to_string()), // Raw blocks are Phase 4
            span: start.merge(Span::new(content_end, content_end)),
        }
    }

    fn parse_bare_call(&mut self, start: Span) -> Decl {
        let expr = self.parse_expr();
        self.expect(&TokenKind::Semi);
        Decl {
            kind: DeclKind::BareCall(expr),
            span: start.merge(self.prev_span()),
        }
    }

    // ── Block / Statement Parsing ────────────────────────────

    fn parse_block(&mut self) -> Block {
        let start = self.peek_span();
        self.expect(&TokenKind::LBrace);

        let mut stmts = Vec::new();
        let mut tail_expr = None;

        while !self.check(&TokenKind::RBrace) && !self.at_eof() {
            // Check for let statement
            if matches!(self.peek(), TokenKind::Let) {
                stmts.push(self.parse_let_stmt());
                continue;
            }

            // Parse expression
            let expr = self.parse_expr();

            // If followed by `;`, it's a statement
            if self.eat(&TokenKind::Semi) {
                stmts.push(Stmt {
                    span: expr.span,
                    kind: StmtKind::Expr(expr),
                });
            } else if self.check(&TokenKind::RBrace) {
                // Trailing expression (no semicolon, at end of block)
                tail_expr = Some(Box::new(expr));
            } else {
                // Missing semicolon — treat as statement anyway
                let span = expr.span;
                stmts.push(Stmt {
                    span,
                    kind: StmtKind::Expr(expr),
                });
            }
        }

        self.expect(&TokenKind::RBrace);
        Block {
            stmts,
            expr: tail_expr,
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_let_stmt(&mut self) -> Stmt {
        let start = self.peek_span();
        self.expect(&TokenKind::Let);
        let (name, _) = self.expect_ident();
        self.expect(&TokenKind::Colon);
        let ty = self.parse_type();
        self.expect(&TokenKind::Eq);
        let value = self.parse_expr();
        self.expect(&TokenKind::Semi);
        Stmt {
            kind: StmtKind::Let { name, ty, value },
            span: start.merge(self.prev_span()),
        }
    }

    // ── Expression Parsing (Pratt) ───────────────────────────

    fn parse_expr(&mut self) -> Expr {
        self.parse_expr_bp(0)
    }

    fn parse_expr_bp(&mut self, min_bp: u8) -> Expr {
        let mut lhs = self.parse_unary();

        loop {
            let op = match self.peek() {
                TokenKind::PipePipe => BinOp::Or,
                TokenKind::AmpAmp => BinOp::And,
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::BangEq => BinOp::Ne,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::LtEq => BinOp::Le,
                TokenKind::GtEq => BinOp::Ge,
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };

            let (l_bp, r_bp) = infix_bp(op);
            if l_bp < min_bp {
                break;
            }

            self.advance(); // consume operator
            let rhs = self.parse_expr_bp(r_bp);
            let span = lhs.span.merge(rhs.span);
            lhs = Expr {
                kind: ExprKind::BinOp {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            };
        }

        lhs
    }

    fn parse_unary(&mut self) -> Expr {
        match self.peek() {
            TokenKind::Bang => {
                let start = self.peek_span();
                self.advance();
                let operand = self.parse_unary();
                let span = start.merge(operand.span);
                Expr {
                    kind: ExprKind::UnaryOp {
                        op: UnaryOp::Not,
                        operand: Box::new(operand),
                    },
                    span,
                }
            }
            TokenKind::Minus => {
                // Only treat as unary if not in an infix position
                // Peek to see if this looks like a negative literal
                let start = self.peek_span();
                self.advance();
                let operand = self.parse_unary();
                let span = start.merge(operand.span);
                Expr {
                    kind: ExprKind::UnaryOp {
                        op: UnaryOp::Neg,
                        operand: Box::new(operand),
                    },
                    span,
                }
            }
            _ => self.parse_postfix(),
        }
    }

    /// Parse a primary expression followed by an optional iterator postfix
    /// chain: `<source>.filter(<pred>).each |p: Type| { .. }`. The `.filter`
    /// and `.each` combinators are the only postfix `.` forms; receiver command
    /// calls like `dl.name()` are glued into a single identifier by the lexer
    /// and never reach here as a `Dot` token.
    fn parse_postfix(&mut self) -> Expr {
        let source = self.parse_primary();
        let start = source.span;
        let mut filter: Option<Box<Expr>> = None;

        while self.check(&TokenKind::Dot) {
            self.advance(); // consume '.'
            let (method, mspan) = self.expect_ident();
            match method.as_str() {
                "filter" => {
                    self.expect(&TokenKind::LParen);
                    let pred = self.parse_expr();
                    self.expect(&TokenKind::RParen);
                    if filter.is_some() {
                        self.diagnostics.push(Diagnostic::error(
                            "multiple `.filter(...)` on one iterator",
                            mspan,
                        ));
                    }
                    filter = Some(Box::new(pred));
                }
                "each" => {
                    let src = self.classify_multicall_source(source);
                    return self.finish_each(src, filter, start);
                }
                other => {
                    self.diagnostics.push(Diagnostic::error(
                        format!(
                            "unknown iterator combinator `.{other}`; expected `.filter` or `.each`"
                        ),
                        mspan,
                    ));
                    return source;
                }
            }
        }

        if filter.is_some() {
            self.diagnostics.push(Diagnostic::error(
                "`.filter(...)` requires a following `.each |p: Type| { .. }`",
                start,
            ));
        }
        source
    }

    /// Classify the expression preceding `.each` into a `MulticallSource`.
    fn classify_multicall_source(&mut self, base: Expr) -> MulticallSource {
        if let ExprKind::Call { name, args } = &base.kind {
            if name == "view" {
                if args.len() != 1 {
                    self.diagnostics.push(Diagnostic::error(
                        "`view(...)` takes exactly one argument (the view name)",
                        base.span,
                    ));
                }
                let v = args.first().cloned().unwrap_or(Expr {
                    kind: ExprKind::StringLit(String::new()),
                    span: base.span,
                });
                return MulticallSource::View(Box::new(v));
            }
            if args.is_empty() && let Some(dot) = name.find('.') {
                let recv = &name[..dot];
                let kind = match &name[dot + 1..] {
                    "files" => Some(ContextType::File),
                    "peers" => Some(ContextType::Peer),
                    "trackers" => Some(ContextType::Tracker),
                    _ => None,
                };
                if let Some(kind) = kind {
                    return MulticallSource::Children {
                        kind,
                        download_recv: recv.to_string(),
                    };
                }
            }
        }
        self.diagnostics.push(Diagnostic::error(
            "expression is not iterable; use `view(...)` or \
             `<download>.files()`/`.peers()`/`.trackers()`",
            base.span,
        ));
        MulticallSource::View(Box::new(base))
    }

    fn parse_primary(&mut self) -> Expr {
        let start = self.peek_span();
        match self.peek().clone() {
            TokenKind::Int(n) => {
                self.advance();
                Expr {
                    kind: ExprKind::IntLit(n),
                    span: start,
                }
            }
            TokenKind::Str(s) => {
                let s = s.clone();
                self.advance();
                Expr {
                    kind: ExprKind::StringLit(s),
                    span: start,
                }
            }
            TokenKind::True => {
                self.advance();
                Expr {
                    kind: ExprKind::BoolLit(true),
                    span: start,
                }
            }
            TokenKind::False => {
                self.advance();
                Expr {
                    kind: ExprKind::BoolLit(false),
                    span: start,
                }
            }
            TokenKind::If => self.parse_if_expr(),
            TokenKind::LParen => self.parse_paren_or_tuple(),
            TokenKind::Ident(name) => {
                let name = name.clone();
                self.advance();
                if self.check(&TokenKind::LParen) {
                    self.parse_call(name, start)
                } else {
                    Expr {
                        kind: ExprKind::Ident(name),
                        span: start,
                    }
                }
            }
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    format!("expected expression, found `{}`", self.peek()),
                    start,
                ));
                self.advance();
                Expr {
                    kind: ExprKind::IntLit(0),
                    span: start,
                }
            }
        }
    }

    fn parse_call(&mut self, name: String, start: Span) -> Expr {
        self.expect(&TokenKind::LParen);
        let mut args = Vec::new();
        while !self.check(&TokenKind::RParen) && !self.at_eof() {
            args.push(self.parse_expr());
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let close = self.expect(&TokenKind::RParen);
        let call_span = start.merge(close.span);

        Expr {
            kind: ExprKind::Call { name, args },
            span: call_span,
        }
    }

    /// Parse the `.each |p: Type| -> ret { body }` tail of an iterator chain.
    /// Called with the `.each` already consumed and the cursor at the opening
    /// `|`.
    fn finish_each(
        &mut self,
        source: MulticallSource,
        filter: Option<Box<Expr>>,
        start: Span,
    ) -> Expr {
        self.expect(&TokenKind::Pipe);
        let (param_name, _) = self.expect_ident();
        self.expect(&TokenKind::Colon);
        let param_type = self.parse_context_type();
        self.expect(&TokenKind::Pipe);

        let ret_ty = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type())
        } else {
            None
        };

        let body = self.parse_block();

        Expr {
            kind: ExprKind::Multicall {
                source,
                filter,
                param_name,
                param_type,
                ret_ty,
                body,
            },
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_if_expr(&mut self) -> Expr {
        let start = self.peek_span();
        self.expect(&TokenKind::If);
        let cond = self.parse_expr();
        let then_block = self.parse_block();
        let else_block = if self.eat(&TokenKind::Else) {
            Some(self.parse_block())
        } else {
            None
        };
        Expr {
            kind: ExprKind::If {
                cond: Box::new(cond),
                then_block,
                else_block,
            },
            span: start.merge(self.prev_span()),
        }
    }

    fn parse_paren_or_tuple(&mut self) -> Expr {
        let start = self.peek_span();
        self.expect(&TokenKind::LParen);

        if self.check(&TokenKind::RParen) {
            self.advance();
            return Expr {
                kind: ExprKind::Tuple(vec![]),
                span: start.merge(self.prev_span()),
            };
        }

        let first = self.parse_expr();
        if self.eat(&TokenKind::Comma) {
            // Tuple
            let mut elems = vec![first];
            while !self.check(&TokenKind::RParen) && !self.at_eof() {
                elems.push(self.parse_expr());
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RParen);
            Expr {
                kind: ExprKind::Tuple(elems),
                span: start.merge(self.prev_span()),
            }
        } else {
            // Parenthesized expression
            self.expect(&TokenKind::RParen);
            first
        }
    }

    fn prev_span(&self) -> Span {
        if self.pos > 0 {
            self.tokens[self.pos - 1].span
        } else {
            Span::new(0, 0)
        }
    }
}

/// A parsed-but-uninterpreted attribute: `#[ name ( args ) ]`. Lowered into a
/// `FnAttr` or value `Attr` once the decorated declaration is known.
struct RawAttr {
    name: String,
    args: Vec<RawAttrArg>,
    span: Span,
}

enum RawAttrArg {
    Positional(RawValue),
    Named { key: String, value: RawValue },
}

enum RawValue {
    Str(String),
    Int(i64),
    Ident(String),
}

fn infix_bp(op: BinOp) -> (u8, u8) {
    match op {
        BinOp::Or => (1, 2),
        BinOp::And => (3, 4),
        BinOp::Eq | BinOp::Ne => (5, 6),
        BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => (7, 8),
        BinOp::Add | BinOp::Sub => (9, 10),
        BinOp::Mul | BinOp::Div | BinOp::Mod => (11, 12),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    fn parse_str(src: &str) -> (Program, Vec<Diagnostic>) {
        let (tokens, lex_diags) = Lexer::new(src).lex();
        assert!(lex_diags.is_empty(), "lex errors: {lex_diags:?}");
        Parser::new(tokens).parse()
    }

    #[test]
    fn parse_const() {
        let (prog, diags) = parse_str(r#"priv const cfg.basedir: string = cat("/home/user/");"#);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        assert_eq!(prog.decls.len(), 1);
        match &prog.decls[0].kind {
            DeclKind::Const {
                name,
                ty,
                is_private,
                ..
            } => {
                assert_eq!(name, "cfg.basedir");
                assert_eq!(*ty, Type::String);
                assert!(*is_private);
            }
            _ => panic!("expected Const"),
        }
    }

    #[test]
    fn parse_bare_call() {
        let (prog, diags) = parse_str(r#"network.port_range.set("50000-50000");"#);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        assert_eq!(prog.decls.len(), 1);
        match &prog.decls[0].kind {
            DeclKind::BareCall(expr) => match &expr.kind {
                ExprKind::Call { name, args } => {
                    assert_eq!(name, "network.port_range.set");
                    assert_eq!(args.len(), 1);
                }
                _ => panic!("expected Call"),
            },
            _ => panic!("expected BareCall"),
        }
    }

    #[test]
    fn parse_fn_with_receiver() {
        let src = r#"
            priv fn data_path(dl: Download) -> string {
                cat(dl.directory(), "/", dl.name())
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        assert_eq!(prog.decls.len(), 1);
        match &prog.decls[0].kind {
            DeclKind::Fn {
                name,
                receiver,
                ret,
                is_private,
                ..
            } => {
                assert_eq!(name, "data_path");
                assert!(is_private);
                let recv = receiver.as_ref().expect("expected receiver");
                assert_eq!(recv.name, "dl");
                assert_eq!(recv.ctx, ContextType::Download);
                assert_eq!(*ret, Some(Type::String));
            }
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_receiver_must_be_first() {
        let src = r#"
            fn bad(x: string, dl: Download) -> void {
                dl.stop();
            }
        "#;
        let (_, diags) = parse_str(src);
        assert!(
            diags.iter().any(|d| d.message.contains("receiver must be the first")),
            "expected receiver-position error: {diags:?}"
        );
    }

    #[test]
    fn parse_event_handler() {
        let src = r#"
            #[on(event.download.finished)]
            priv fn move_complete(dl: Download) {
                dl.save_full_session();
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        match &prog.decls[0].kind {
            DeclKind::Fn {
                name,
                attrs,
                receiver,
                ..
            } => {
                assert_eq!(name, "move_complete");
                assert_eq!(receiver.as_ref().unwrap().ctx, ContextType::Download);
                assert_eq!(attrs.len(), 1);
                match &attrs[0].kind {
                    FnAttrKind::On { event, key } => {
                        assert_eq!(event, "event.download.finished");
                        assert_eq!(*key, None);
                    }
                    _ => panic!("expected On attribute"),
                }
            }
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_schedule() {
        let src = r#"
            #[schedule(delay = 10, interval = 10)]
            fn watch_start() -> void {
                load.start_verbose(cat(cfg.watch, "*.torrent"));
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        match &prog.decls[0].kind {
            DeclKind::Fn { name, attrs, .. } => {
                assert_eq!(name, "watch_start");
                assert_eq!(attrs.len(), 1);
                match &attrs[0].kind {
                    FnAttrKind::Schedule {
                        name: key,
                        delay,
                        interval,
                    } => {
                        assert_eq!(*key, None);
                        assert_eq!(*delay, 10);
                        assert_eq!(*interval, 10);
                    }
                    _ => panic!("expected Schedule attribute"),
                }
            }
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_schedule_with_name_override() {
        let src = r#"
            #[schedule("custom_key", delay = 5, interval = 60)]
            fn ticker() -> void {
                print("tick");
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        match &prog.decls[0].kind {
            DeclKind::Fn { attrs, .. } => match &attrs[0].kind {
                FnAttrKind::Schedule { name, .. } => {
                    assert_eq!(name.as_deref(), Some("custom_key"));
                }
                _ => panic!("expected Schedule attribute"),
            },
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_attr_on_non_fn_errors() {
        let src = r#"#[schedule(delay = 1, interval = 1)] const x: value = 1;"#;
        let (_, diags) = parse_str(src);
        assert!(
            diags.iter().any(|d| d.message.contains("only valid on functions")),
            "expected attribute-position error: {diags:?}"
        );
    }

    #[test]
    fn parse_operators() {
        let src = r#"
            fn test() -> value {
                1 + 2 * 3
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        match &prog.decls[0].kind {
            DeclKind::Fn { body, .. } => {
                let tail = body.expr.as_ref().unwrap();
                // Should be Add(1, Mul(2, 3)) due to precedence
                match &tail.kind {
                    ExprKind::BinOp {
                        op: BinOp::Add,
                        rhs,
                        ..
                    } => match &rhs.kind {
                        ExprKind::BinOp {
                            op: BinOp::Mul, ..
                        } => {}
                        _ => panic!("expected Mul on rhs"),
                    },
                    _ => panic!("expected Add"),
                }
            }
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_if_else() {
        let src = r#"
            fn test(self: Download) -> string {
                if d.is_multi_file() {
                    cat(d.directory(), "/")
                } else {
                    cat(d.directory(), "/", d.name())
                }
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        match &prog.decls[0].kind {
            DeclKind::Fn { body, .. } => {
                let tail = body.expr.as_ref().unwrap();
                match &tail.kind {
                    ExprKind::If { else_block, .. } => {
                        assert!(else_block.is_some());
                    }
                    _ => panic!("expected If"),
                }
            }
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_multicall_view() {
        let src = r#"
            fn test() -> void {
                view("main").each |dl: Download| -> (string, value) {
                    (dl.name(), dl.size_bytes())
                };
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        match &prog.decls[0].kind {
            DeclKind::Fn { body, .. } => {
                assert_eq!(body.stmts.len(), 1);
                match &body.stmts[0].kind {
                    StmtKind::Expr(expr) => match &expr.kind {
                        ExprKind::Multicall {
                            source,
                            filter,
                            param_name,
                            param_type,
                            ret_ty,
                            ..
                        } => {
                            assert!(matches!(source, MulticallSource::View(_)));
                            assert!(filter.is_none());
                            assert_eq!(param_name, "dl");
                            assert_eq!(*param_type, ContextType::Download);
                            assert!(ret_ty.is_some());
                        }
                        _ => panic!("expected Multicall"),
                    },
                    _ => panic!("expected Expr stmt"),
                }
            }
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_multicall_children_with_filter() {
        let src = r#"
            fn test(dl: Download) -> void {
                dl.files().filter("*.mkv").each |f: File| {
                    f.priority.set(0);
                };
            }
        "#;
        let (prog, diags) = parse_str(src);
        assert!(diags.is_empty(), "parse errors: {diags:?}");
        match &prog.decls[0].kind {
            DeclKind::Fn { body, .. } => match &body.stmts[0].kind {
                StmtKind::Expr(expr) => match &expr.kind {
                    ExprKind::Multicall {
                        source,
                        filter,
                        param_type,
                        ..
                    } => {
                        match source {
                            MulticallSource::Children {
                                kind,
                                download_recv,
                            } => {
                                assert_eq!(*kind, ContextType::File);
                                assert_eq!(download_recv, "dl");
                            }
                            _ => panic!("expected Children source"),
                        }
                        assert!(filter.is_some());
                        assert_eq!(*param_type, ContextType::File);
                    }
                    _ => panic!("expected Multicall"),
                },
                _ => panic!("expected Expr stmt"),
            },
            _ => panic!("expected Fn"),
        }
    }

    #[test]
    fn parse_multicall_old_syntax_rejected() {
        // The legacy `d.each(...) |..|` call form is no longer valid surface.
        let src = r#"
            fn test() -> void {
                d.each("main") |dl: Download| { dl.stop(); };
            }
        "#;
        let (_prog, diags) = parse_str(src);
        assert!(!diags.is_empty(), "expected parse error for legacy d.each form");
    }

    #[test]
    fn parse_multicall_filter_without_each_errors() {
        let src = r#"
            fn test() -> void {
                view("main").filter(d.complete());
            }
        "#;
        let (_prog, diags) = parse_str(src);
        assert!(!diags.is_empty(), "expected error: filter without each");
    }
}
