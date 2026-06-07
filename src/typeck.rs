use std::collections::HashMap;

use crate::ast::*;
use crate::diagnostics::{Diagnostic, Span};
use crate::registry::{Context, Registry};

#[derive(Debug, Clone)]
pub enum Symbol {
    Const {
        ty: Type,
    },
    Var {
        ty: Type,
    },
    Fn {
        params: Vec<Type>,
        self_ctx: Option<ContextType>,
        ret: Type,
    },
    Param {
        ty: Type,
        ctx: Option<ContextType>,
    },
    LocalVar {
        ty: Type,
    },
}

impl Symbol {
    pub fn ty(&self) -> &Type {
        match self {
            Symbol::Const { ty }
            | Symbol::Var { ty }
            | Symbol::Param { ty, .. }
            | Symbol::LocalVar { ty } => ty,
            Symbol::Fn { ret, .. } => ret,
        }
    }
}

pub struct TypeChecker {
    registry: Registry,
    symbols: HashMap<String, Symbol>,
    diagnostics: Vec<Diagnostic>,
}

impl TypeChecker {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            symbols: HashMap::new(),
            diagnostics: Vec::new(),
        }
    }

    pub fn check(mut self, program: &Program) -> Vec<Diagnostic> {
        // Pass 1: collect all top-level declarations
        for decl in &program.decls {
            self.collect_decl(decl);
        }

        // Pass 2: type-check all bodies
        for decl in &program.decls {
            self.check_decl(decl);
        }

        self.diagnostics
    }

    // ── Pass 1: Collection ───────────────────────────────────

    fn collect_decl(&mut self, decl: &Decl) {
        match &decl.kind {
            DeclKind::Const { name, ty, .. } => {
                self.symbols
                    .insert(name.clone(), Symbol::Const { ty: ty.clone() });
            }
            DeclKind::Var { name, ty, .. } => {
                self.symbols
                    .insert(name.clone(), Symbol::Var { ty: ty.clone() });
            }
            DeclKind::Fn {
                name,
                params,
                receiver,
                ret,
                ..
            } => {
                let param_types: Vec<Type> = params.iter().map(|p| p.ty.clone()).collect();
                let ret_ty = ret.clone().unwrap_or(Type::Void);
                self.symbols.insert(
                    name.clone(),
                    Symbol::Fn {
                        params: param_types,
                        self_ctx: receiver.as_ref().map(|r| r.ctx.clone()),
                        ret: ret_ty,
                    },
                );
            }
            _ => {}
        }
    }

    // ── Pass 2: Checking ─────────────────────────────────────

    fn check_decl(&mut self, decl: &Decl) {
        match &decl.kind {
            DeclKind::Const { value, ty, .. } => {
                let val_ty = self.check_expr(value, Context::Global, &HashMap::new());
                self.check_assignable(&val_ty, ty, value.span);
            }
            DeclKind::Var { value, ty, .. } => {
                let val_ty = self.check_expr(value, Context::Global, &HashMap::new());
                self.check_assignable(&val_ty, ty, value.span);
            }
            DeclKind::Fn {
                attrs,
                params,
                receiver,
                ret,
                body,
                ..
            } => {
                let ctx = receiver
                    .as_ref()
                    .map(|r| Context::from_context_type(&r.ctx))
                    .unwrap_or(Context::Global);

                let mut locals = HashMap::new();
                // The receiver binds a context: `dl.method()` resolves via this
                // entry, and bare `d.*` resolves via the active `ctx`.
                if let Some(r) = receiver {
                    locals.insert(
                        r.name.clone(),
                        Symbol::Param {
                            ty: Type::Void,
                            ctx: Some(r.ctx.clone()),
                        },
                    );
                }
                for (i, param) in params.iter().enumerate() {
                    locals.insert(
                        param.name.clone(),
                        Symbol::Param {
                            ty: param.ty.clone(),
                            ctx: None,
                        },
                    );
                    // Also register as argument.N
                    locals.insert(
                        format!("argument.{i}"),
                        Symbol::Param {
                            ty: param.ty.clone(),
                            ctx: None,
                        },
                    );
                }

                let body_ty = self.check_block(body, ctx, &locals);
                if let Some(ret_ty) = ret {
                    self.check_assignable(&body_ty, ret_ty, body.span);
                }

                self.check_fn_attrs(attrs, receiver, params, body.span);
            }
            DeclKind::BareCall(expr) => {
                self.check_expr(expr, Context::Global, &HashMap::new());
            }
            DeclKind::Import(_) | DeclKind::Raw(_) => {}
        }
    }

    fn check_fn_attrs(
        &mut self,
        attrs: &[FnAttr],
        receiver: &Option<Receiver>,
        params: &[Param],
        span: Span,
    ) {
        let mut has_schedule = false;
        let mut has_on = false;
        for attr in attrs {
            match &attr.kind {
                FnAttrKind::Schedule { .. } => {
                    if has_schedule {
                        self.diagnostics.push(Diagnostic::error(
                            "duplicate `#[schedule]` attribute",
                            attr.span,
                        ));
                    }
                    has_schedule = true;
                    if receiver.is_some() {
                        self.diagnostics.push(Diagnostic::error(
                            "scheduled functions run in Global context and cannot take a receiver",
                            attr.span,
                        ));
                    }
                    if !params.is_empty() {
                        self.diagnostics.push(Diagnostic::error(
                            "scheduled functions cannot take parameters",
                            attr.span,
                        ));
                    }
                }
                FnAttrKind::On { event, .. } => {
                    has_on = true;
                    // The event determines the context the handler runs in.
                    let expected = if event.contains("download") {
                        Some(ContextType::Download)
                    } else {
                        None
                    };
                    if let Some(expected) = expected {
                        match receiver {
                            Some(r) if r.ctx == expected => {}
                            Some(r) => self.diagnostics.push(Diagnostic::error(
                                format!(
                                    "event `{event}` provides {expected} context, but handler binds a {} receiver",
                                    r.ctx
                                ),
                                attr.span,
                            )),
                            None => self.diagnostics.push(Diagnostic::error(
                                format!(
                                    "event `{event}` provides {expected} context; bind a receiver like `(dl: {expected})`"
                                ),
                                attr.span,
                            )),
                        }
                    }
                }
            }
        }
        if has_schedule && has_on {
            self.diagnostics.push(Diagnostic::error(
                "a function cannot be both `#[schedule]` and `#[on]`",
                span,
            ));
        }
    }

    fn check_block(
        &mut self,
        block: &Block,
        ctx: Context,
        outer_locals: &HashMap<String, Symbol>,
    ) -> Type {
        let mut locals = outer_locals.clone();

        for stmt in &block.stmts {
            match &stmt.kind {
                StmtKind::Expr(expr) => {
                    self.check_expr(expr, ctx, &locals);
                }
                StmtKind::Let { name, ty, value } => {
                    let val_ty = self.check_expr(value, ctx, &locals);
                    self.check_assignable(&val_ty, ty, value.span);
                    locals.insert(name.clone(), Symbol::LocalVar { ty: ty.clone() });
                }
            }
        }

        if let Some(tail) = &block.expr {
            self.check_expr(tail, ctx, &locals)
        } else {
            Type::Void
        }
    }

    fn check_expr(
        &mut self,
        expr: &Expr,
        ctx: Context,
        locals: &HashMap<String, Symbol>,
    ) -> Type {
        match &expr.kind {
            ExprKind::IntLit(_) => Type::Value,
            ExprKind::StringLit(_) => Type::String,
            ExprKind::BoolLit(_) => Type::Bool,

            ExprKind::Ident(name) => {
                // Check locals first, then globals
                if let Some(sym) = locals.get(name) {
                    return sym.ty().clone();
                }
                if let Some(sym) = self.symbols.get(name) {
                    return sym.ty().clone();
                }
                // Could be a builtin command used as a reference
                if let Some(cmd) = self.registry.lookup(name) {
                    if !cmd.context.available_in(ctx) {
                        self.diagnostics.push(
                            Diagnostic::error(
                                format!(
                                    "`{name}` requires {} context",
                                    cmd.context
                                ),
                                expr.span,
                            )
                            .with_help(format!(
                                "declare this function with `self: {}` or use inside a matching multicall",
                                match cmd.context {
                                    Context::Download => "Download",
                                    Context::File => "File",
                                    Context::Peer => "Peer",
                                    Context::Tracker => "Tracker",
                                    Context::Global => "Global",
                                }
                            )),
                        );
                    }
                    return cmd.return_type.clone();
                }
                // Unknown — might be a user-defined method not yet visible
                // In a complete impl, we'd error here; for now, be permissive
                Type::Void
            }

            ExprKind::Call { name, args } => {
                self.check_call(name, args, expr.span, ctx, locals)
            }

            ExprKind::If {
                cond,
                then_block,
                else_block,
            } => {
                let cond_ty = self.check_expr(cond, ctx, locals);
                // Condition should be bool-ish (bool or value)
                if !matches!(cond_ty, Type::Bool | Type::Value) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("condition must be `bool` or `value`, found `{cond_ty}`"),
                        cond.span,
                    ));
                }

                let then_ty = self.check_block(then_block, ctx, locals);
                if let Some(else_blk) = else_block {
                    let else_ty = self.check_block(else_blk, ctx, locals);
                    if then_ty != else_ty && then_ty != Type::Void && else_ty != Type::Void {
                        // Types should match for value-producing if/else
                        self.diagnostics.push(Diagnostic::error(
                            format!(
                                "if/else branches have incompatible types: `{then_ty}` vs `{else_ty}`"
                            ),
                            expr.span,
                        ));
                    }
                    then_ty
                } else {
                    Type::Void
                }
            }

            ExprKind::BinOp { op, lhs, rhs } => {
                let lhs_ty = self.check_expr(lhs, ctx, locals);
                let rhs_ty = self.check_expr(rhs, ctx, locals);
                self.check_binop(*op, &lhs_ty, &rhs_ty, expr.span)
            }

            ExprKind::UnaryOp { op, operand } => {
                let operand_ty = self.check_expr(operand, ctx, locals);
                match op {
                    UnaryOp::Not => {
                        if !matches!(operand_ty, Type::Bool | Type::Value) {
                            self.diagnostics.push(Diagnostic::error(
                                format!("`!` requires `bool` or `value`, found `{operand_ty}`"),
                                expr.span,
                            ));
                        }
                        Type::Bool
                    }
                    UnaryOp::Neg => {
                        if !matches!(operand_ty, Type::Value) {
                            self.diagnostics.push(Diagnostic::error(
                                format!("`-` requires `value`, found `{operand_ty}`"),
                                expr.span,
                            ));
                        }
                        Type::Value
                    }
                }
            }

            ExprKind::Tuple(elems) => {
                let types: Vec<Type> = elems
                    .iter()
                    .map(|e| self.check_expr(e, ctx, locals))
                    .collect();
                Type::Tuple(types)
            }

            ExprKind::Block(block) => self.check_block(block, ctx, locals),

            ExprKind::Multicall {
                source,
                filter,
                param_name,
                param_type,
                ret_ty,
                body,
            } => {
                // The source determines which context this multicall yields.
                // Validate the closure's declared param type against it, and
                // validate the optional filter per source.
                match source {
                    MulticallSource::View(view) => {
                        self.check_expr(view, ctx, locals);
                        if *param_type != ContextType::Download {
                            self.diagnostics.push(Diagnostic::error(
                                format!(
                                    "`view(...)` yields `Download`, but the closure binds `{param_type}`"
                                ),
                                expr.span,
                            ));
                        }
                        // A filter on a view is a boolean predicate evaluated in
                        // the Download context (the closure param is not yet in
                        // scope, so it uses bare `d.*`).
                        if let Some(pred) = filter {
                            let pty = self.check_expr(pred, Context::Download, locals);
                            self.check_assignable(&pty, &Type::Bool, pred.span);
                        }
                    }
                    MulticallSource::Children {
                        kind,
                        download_recv,
                    } => {
                        // The receiver must be a Download in scope, and the
                        // active context must be Download so the emitted target
                        // (`$d.hash=`) resolves.
                        let recv_ok = matches!(
                            locals.get(download_recv),
                            Some(Symbol::Param {
                                ctx: Some(ContextType::Download),
                                ..
                            })
                        );
                        if !recv_ok || ctx != Context::Download {
                            self.diagnostics.push(Diagnostic::error(
                                format!(
                                    "`{download_recv}` is not a `Download` in scope; \
                                     iterate files/peers/trackers inside a `view(...).each |dl: Download|` \
                                     or a `Download`-receiver function"
                                ),
                                expr.span,
                            ));
                        }
                        if *param_type != *kind {
                            self.diagnostics.push(Diagnostic::error(
                                format!(
                                    "this iterator yields `{kind}`, but the closure binds `{param_type}`"
                                ),
                                expr.span,
                            ));
                        }
                        // Only file iteration takes a (glob) filter.
                        if let Some(filt) = filter {
                            if *kind == ContextType::File {
                                let fty = self.check_expr(filt, ctx, locals);
                                self.check_assignable(&fty, &Type::String, filt.span);
                            } else {
                                self.diagnostics.push(Diagnostic::error(
                                    format!("`{kind}` iteration does not support `.filter(...)`"),
                                    filt.span,
                                ));
                            }
                        }
                    }
                }

                // Type-check the body in the yielded context.
                let inner_ctx = Context::from_context_type(param_type);
                let mut inner_locals = locals.clone();
                inner_locals.insert(
                    param_name.clone(),
                    Symbol::Param {
                        ty: Type::Void, // The param represents a context, not a value
                        ctx: Some(param_type.clone()),
                    },
                );

                let body_ty = self.check_block(body, inner_ctx, &inner_locals);

                if let Some(declared_ret) = ret_ty {
                    self.check_assignable(&body_ty, declared_ret, body.span);
                }

                Type::List
            }
        }
    }

    fn check_call(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
        ctx: Context,
        locals: &HashMap<String, Symbol>,
    ) -> Type {
        // Check args first
        let arg_types: Vec<Type> = args
            .iter()
            .map(|a| self.check_expr(a, ctx, locals))
            .collect();

        // Check if it's a method call on a local parameter (e.g., dl.stop())
        if let Some(dot_pos) = name.find('.') {
            let receiver = &name[..dot_pos];
            let method = &name[dot_pos + 1..];
            if let Some(Symbol::Param {
                ctx: Some(param_ctx),
                ..
            }) = locals.get(receiver)
            {
                // Resolve to context command: dl.stop -> d.stop
                let resolved = format!("{}{method}", Context::from_context_type(param_ctx).command_prefix());
                return self.check_resolved_call(&resolved, &arg_types, span, ctx);
            }
        }

        // Check if it's a user-defined function
        if let Some(sym) = self.symbols.get(name).cloned() {
            match &sym {
                Symbol::Fn {
                    params,
                    self_ctx,
                    ret,
                } => {
                    // Check context requirement
                    if let Some(fn_ctx) = self_ctx {
                        let required = Context::from_context_type(fn_ctx);
                        if !required.available_in(ctx) && ctx != required {
                            self.diagnostics.push(
                                Diagnostic::error(
                                    format!(
                                        "`{name}` requires {fn_ctx} context"
                                    ),
                                    span,
                                ),
                            );
                        }
                    }
                    // Check argument count
                    if arg_types.len() != params.len() {
                        self.diagnostics.push(Diagnostic::error(
                            format!(
                                "`{name}` expects {} argument(s), found {}",
                                params.len(),
                                arg_types.len()
                            ),
                            span,
                        ));
                    } else {
                        for (i, (arg_ty, param_ty)) in
                            arg_types.iter().zip(params.iter()).enumerate()
                        {
                            if !types_compatible(arg_ty, param_ty) {
                                self.diagnostics.push(Diagnostic::error(
                                    format!(
                                        "argument {} of `{name}`: expected `{param_ty}`, found `{arg_ty}`",
                                        i + 1
                                    ),
                                    span,
                                ));
                            }
                        }
                    }
                    return ret.clone();
                }
                // Calling a const/var as a getter (no args)
                _ => return sym.ty().clone(),
            }
        }

        // Check registry
        self.check_resolved_call(name, &arg_types, span, ctx)
    }

    fn check_resolved_call(
        &mut self,
        name: &str,
        arg_types: &[Type],
        span: Span,
        ctx: Context,
    ) -> Type {
        if let Some(cmd) = self.registry.lookup(name) {
            // Context check
            if !cmd.context.available_in(ctx) {
                self.diagnostics.push(
                    Diagnostic::error(
                        format!("`{name}` requires {} context", cmd.context),
                        span,
                    )
                    .with_help(format!(
                        "declare this function with `self: {}` or use inside a matching multicall",
                        match cmd.context {
                            Context::Download => "Download",
                            Context::File => "File",
                            Context::Peer => "Peer",
                            Context::Tracker => "Tracker",
                            Context::Global => "Global",
                        }
                    )),
                );
            }

            // Argument count check
            if !cmd.variadic {
                if arg_types.len() != cmd.params.len() {
                    self.diagnostics.push(Diagnostic::error(
                        format!(
                            "`{name}` expects {} argument(s), found {}",
                            cmd.params.len(),
                            arg_types.len()
                        ),
                        span,
                    ));
                }
            } else if arg_types.len() < cmd.params.len() {
                // Variadic but not enough base args
                // cat() with 0 args is fine, so only check if there's a minimum
                if !cmd.params.is_empty() && arg_types.len() < cmd.params.len() {
                    self.diagnostics.push(Diagnostic::error(
                        format!(
                            "`{name}` expects at least {} argument(s), found {}",
                            cmd.params.len(),
                            arg_types.len()
                        ),
                        span,
                    ));
                }
            }

            // Type check fixed params
            for (i, (arg_ty, param_ty)) in
                arg_types.iter().zip(cmd.params.iter()).enumerate()
            {
                if !types_compatible(arg_ty, param_ty) {
                    self.diagnostics.push(Diagnostic::error(
                        format!(
                            "argument {} of `{name}`: expected `{param_ty}`, found `{arg_ty}`",
                            i + 1
                        ),
                        span,
                    ));
                }
            }

            cmd.return_type.clone()
        } else {
            // Unknown command — could be a user-defined one we haven't seen
            self.diagnostics.push(Diagnostic::error(format!("unbound command `{name}`"), span));
            Type::Void
        }
    }

    fn check_binop(&mut self, op: BinOp, lhs: &Type, rhs: &Type, span: Span) -> Type {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                if !matches!(lhs, Type::Value | Type::Bool) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("`{op}` requires `value` operands, left side is `{lhs}`"),
                        span,
                    ));
                }
                if !matches!(rhs, Type::Value | Type::Bool) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("`{op}` requires `value` operands, right side is `{rhs}`"),
                        span,
                    ));
                }
                Type::Value
            }
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                if !matches!(lhs, Type::Value | Type::Bool) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("`{op}` requires `value` operands, left side is `{lhs}`"),
                        span,
                    ));
                }
                if !matches!(rhs, Type::Value | Type::Bool) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("`{op}` requires `value` operands, right side is `{rhs}`"),
                        span,
                    ));
                }
                Type::Bool
            }
            BinOp::Eq | BinOp::Ne => {
                if !types_compatible(lhs, rhs) && !types_compatible(rhs, lhs) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("`{op}` operands must have compatible types: `{lhs}` vs `{rhs}`"),
                        span,
                    ));
                }
                Type::Bool
            }
            BinOp::And | BinOp::Or => {
                if !matches!(lhs, Type::Bool | Type::Value) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("`{op}` requires `bool` operands, left side is `{lhs}`"),
                        span,
                    ));
                }
                if !matches!(rhs, Type::Bool | Type::Value) {
                    self.diagnostics.push(Diagnostic::error(
                        format!("`{op}` requires `bool` operands, right side is `{rhs}`"),
                        span,
                    ));
                }
                Type::Bool
            }
        }
    }

    fn check_assignable(&mut self, from: &Type, to: &Type, span: Span) {
        if !types_compatible(from, to) {
            self.diagnostics.push(Diagnostic::error(
                format!("expected `{to}`, found `{from}`"),
                span,
            ));
        }
    }
}

fn types_compatible(from: &Type, to: &Type) -> bool {
    if from == to {
        return true;
    }
    // Implicit coercions
    match (from, to) {
        // value <-> bool
        (Type::Value, Type::Bool) | (Type::Bool, Type::Value) => true,
        // anything -> string (via cat)
        (_, Type::String) => true,
        // void is compatible with anything (for functions that don't return)
        (Type::Void, _) | (_, Type::Void) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn check_str(src: &str) -> Vec<Diagnostic> {
        let (tokens, _) = Lexer::new(src).lex();
        let (program, _) = Parser::new(tokens).parse();
        let registry = Registry::new();
        TypeChecker::new(registry).check(&program)
    }

    #[test]
    fn valid_const() {
        let diags = check_str(r#"priv const cfg.basedir: string = cat("/home/user/");"#);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn valid_bare_call() {
        let diags = check_str(r#"network.port_range.set("50000-50000");"#);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn context_error() {
        let diags = check_str(r#"
            fn bad_func() -> string {
                d.name()
            }
        "#);
        assert!(!diags.is_empty());
        assert!(diags[0].message.contains("requires Download context"));
    }

    #[test]
    fn valid_view_multicall() {
        let diags = check_str(r#"
            fn test() -> void {
                view("seeding").each |dl: Download| { dl.stop(); };
            }
        "#);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn valid_children_multicall() {
        let diags = check_str(r#"
            fn test(dl: Download) -> void {
                dl.files().filter("*.mkv").each |f: File| { f.priority.set(0); };
            }
        "#);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn multicall_param_type_mismatch() {
        // dl.files() yields File, but the closure binds Peer.
        let diags = check_str(r#"
            fn test(dl: Download) -> void {
                dl.files().each |p: Peer| { p.disconnect(); };
            }
        "#);
        assert!(!diags.is_empty());
        assert!(
            diags.iter().any(|d| d.message.contains("yields `File`")),
            "{diags:?}"
        );
    }

    #[test]
    fn multicall_view_wrong_binding() {
        let diags = check_str(r#"
            fn test() -> void {
                view("main").each |f: File| { f.priority.set(0); };
            }
        "#);
        assert!(!diags.is_empty());
        assert!(
            diags.iter().any(|d| d.message.contains("`view(...)` yields `Download`")),
            "{diags:?}"
        );
    }

    #[test]
    fn multicall_filter_on_peers_errors() {
        let diags = check_str(r#"
            fn test(dl: Download) -> void {
                dl.peers().filter("x").each |p: Peer| { p.disconnect(); };
            }
        "#);
        assert!(!diags.is_empty());
        assert!(
            diags.iter().any(|d| d.message.contains("does not support `.filter")),
            "{diags:?}"
        );
    }

    #[test]
    fn multicall_children_outside_download_errors() {
        // No Download in scope → cannot thread the target hash.
        let diags = check_str(r#"
            fn test(dl: Download) -> void {
                dl.peers().each |p: Peer| { p.disconnect(); };
            }
        "#);
        // This one is valid (dl is a Download). The invalid case:
        let bad = check_str(r#"
            fn test() -> void {
                dl.peers().each |p: Peer| { p.disconnect(); };
            }
        "#);
        assert!(diags.is_empty(), "{diags:?}");
        assert!(!bad.is_empty());
        assert!(
            bad.iter().any(|d| d.message.contains("not a `Download` in scope")),
            "{bad:?}"
        );
    }

    #[test]
    fn valid_download_context() {
        let diags = check_str(r#"
            fn good_func(dl: Download) -> string {
                dl.name()
            }
        "#);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn valid_event_handler() {
        let diags = check_str(r#"
            #[on(event.download.finished)]
            priv fn move_complete(dl: Download) {
                dl.save_full_session();
            }
        "#);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn event_handler_context_mismatch() {
        let diags = check_str(r#"
            #[on(event.download.finished)]
            priv fn bad(t: Tracker) {
                t.url();
            }
        "#);
        assert!(
            diags.iter().any(|d| d.message.contains("provides Download context")),
            "{diags:?}"
        );
    }

    #[test]
    fn schedule_with_receiver_errors() {
        let diags = check_str(r#"
            #[schedule(delay = 10, interval = 10)]
            fn bad(dl: Download) -> void {
                dl.stop();
            }
        "#);
        assert!(
            diags.iter().any(|d| d.message.contains("cannot take a receiver")),
            "{diags:?}"
        );
    }

    #[test]
    fn operator_type_error() {
        let diags = check_str(r#"
            fn bad() -> value {
                d.name() + 1
            }
        "#);
        // d.name() not in download context, but also + on string
        assert!(!diags.is_empty());
    }

    #[test]
    fn valid_schedule() {
        let diags = check_str(r#"
            #[schedule(delay = 10, interval = 10)]
            fn test() -> void {
                print("hello");
            }
        "#);
        assert!(diags.is_empty(), "{diags:?}");
    }
}
