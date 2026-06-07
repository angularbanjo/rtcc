use std::collections::HashMap;

use crate::ast::*;
use crate::registry::Context;

/// Tracks where we are emitting code to choose the right output form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmitCtx {
    /// Top-level: `cmd = args`
    TopLevel,
    /// Nested inside another expression: `(cmd, args)`
    Nested,
    /// Inside a quoted function body: `cmd = args ; cmd2 = args2`
    Quoted,
}

#[derive(Clone, Debug)]
struct CodegenState {
    param_aliases: HashMap<String, String>,
    context_params: HashMap<String, String>,
    local_exprs: HashMap<String, Expr>,
    quote_depth: u32,
}

pub struct CodeGen {
    output: String,
    anon_counter: usize,
    anon_methods: Vec<String>,
    /// Maps function parameter names to `argument.N`
    param_aliases: HashMap<String, String>,
    /// Maps multicall closure parameter names to their context prefix (e.g., "dl" → "d.")
    context_params: HashMap<String, String>,
    /// Maps local variable names to their defining expressions (for inlining)
    local_exprs: HashMap<String, Expr>,
    /// Tracks how many levels of quoting we're inside (for string escaping)
    quote_depth: u32,
}

impl CodeGen {
    pub fn generate(program: &Program) -> String {
        let mut cg = CodeGen {
            output: String::new(),
            anon_counter: 0,
            anon_methods: Vec::new(),
            param_aliases: HashMap::new(),
            context_params: HashMap::new(),
            local_exprs: HashMap::new(),
            quote_depth: 0,
        };

        for decl in &program.decls {
            cg.emit_decl(decl);
        }

        // Prepend any generated anonymous methods
        if !cg.anon_methods.is_empty() {
            let mut result = String::new();
            for method in &cg.anon_methods {
                result.push_str(method);
                result.push('\n');
            }
            result.push('\n');
            result.push_str(&cg.output);
            result
        } else {
            cg.output
        }
    }

    fn save_state(&self) -> CodegenState {
        CodegenState {
            param_aliases: self.param_aliases.clone(),
            context_params: self.context_params.clone(),
            local_exprs: self.local_exprs.clone(),
            quote_depth: self.quote_depth,
        }
    }

    fn restore_state(&mut self, state: CodegenState) {
        self.param_aliases = state.param_aliases;
        self.context_params = state.context_params;
        self.local_exprs = state.local_exprs;
        self.quote_depth = state.quote_depth;
    }

    /// Returns the properly escaped quote character for the current nesting depth.
    /// depth 0: `"`, depth 1: `\"`, depth 2: `\\\"`, etc.
    fn escaped_quote(&self) -> String {
        if self.quote_depth == 0 {
            "\"".to_string()
        } else {
            let num_backslashes = (1usize << self.quote_depth) - 1;
            "\\".repeat(num_backslashes) + "\""
        }
    }

    fn emit_decl(&mut self, decl: &Decl) {
        match &decl.kind {
            DeclKind::Const {
                name,
                ty,
                value,
                is_private,
            } => {
                let mut flags = Vec::new();
                if *is_private {
                    flags.push("private");
                }
                flags.push("const");
                flags.push(type_flag(ty));
                let flags_str = flags.join("|");
                let val = self.emit_expr(value, EmitCtx::Nested);
                self.output
                    .push_str(&format!("method.insert = {name}, {flags_str}, {val}\n"));
            }

            DeclKind::Var {
                name,
                ty,
                value,
                is_private,
                attrs,
            } => {
                let mut flags = Vec::new();
                if *is_private {
                    flags.push("private".to_string());
                }
                for attr in attrs {
                    match attr {
                        Attr::Static => flags.push("static".to_string()),
                        Attr::Rlookup => flags.push("rlookup".to_string()),
                    }
                }
                flags.push(type_flag(ty).to_string());
                let flags_str = flags.join("|");
                let val = self.emit_expr(value, EmitCtx::Nested);
                self.output
                    .push_str(&format!("method.insert = {name}, {flags_str}, {val}\n"));
            }

            DeclKind::Fn {
                name,
                attrs,
                params,
                receiver,
                body,
                is_private,
                ..
            } => {
                let mut flags = vec!["simple".to_string()];
                if *is_private {
                    flags.push("private".to_string());
                }
                let flags_str = flags.join("|");

                let saved = self.save_state();
                // The receiver resolves `dl.method` → `d.method` in the body,
                // exactly like a multicall closure parameter.
                if let Some(r) = receiver {
                    self.context_params.insert(
                        r.name.clone(),
                        Context::from_context_type(&r.ctx).command_prefix().to_string(),
                    );
                }
                for (i, param) in params.iter().enumerate() {
                    self.param_aliases
                        .insert(param.name.clone(), format!("argument.{i}"));
                }

                let body_str = self.emit_quoted_block(body);
                self.restore_state(saved);

                // Every function is a real callable method. Attributes only add a
                // registration line that references it by name.
                self.output.push_str(&format!(
                    "method.insert = {name}, {flags_str}, {body_str}\n"
                ));

                for attr in attrs {
                    match &attr.kind {
                        FnAttrKind::Schedule {
                            name: key,
                            delay,
                            interval,
                        } => {
                            let key = key.clone().unwrap_or_else(|| name.clone());
                            self.output.push_str(&format!(
                                "schedule2 = {key}, {delay}, {interval}, \"{name}=\"\n"
                            ));
                        }
                        FnAttrKind::On { event, key } => {
                            let key = key.clone().unwrap_or_else(|| name.clone());
                            self.output.push_str(&format!(
                                "method.set_key = {event}, {key}, \"{name}=\"\n"
                            ));
                        }
                    }
                }
            }

            DeclKind::BareCall(expr) => {
                let s = self.emit_expr(expr, EmitCtx::TopLevel);
                self.output.push_str(&s);
                self.output.push('\n');
            }

            DeclKind::Import(_) => {}

            DeclKind::Raw(content) => {
                self.output.push_str(content);
                self.output.push('\n');
            }
        }
    }

    fn emit_expr(&mut self, expr: &Expr, ctx: EmitCtx) -> String {
        match &expr.kind {
            ExprKind::IntLit(n) => n.to_string(),

            ExprKind::BoolLit(b) => {
                if *b { "1" } else { "0" }.to_string()
            }

            ExprKind::StringLit(s) => match ctx {
                EmitCtx::TopLevel | EmitCtx::Quoted => s.clone(),
                EmitCtx::Nested => {
                    let q = self.escaped_quote();
                    format!("{q}{s}{q}")
                }
            },

            ExprKind::Ident(name) => self.emit_ident(name, ctx),

            ExprKind::Call { name, args } => {
                let resolved = self.resolve_call_name(name);
                self.emit_call(&resolved, args, ctx)
            }

            ExprKind::If {
                cond,
                then_block,
                else_block,
            } => self.emit_if(cond, then_block, else_block.as_ref(), ctx),

            ExprKind::BinOp { op, lhs, rhs } => self.emit_binop(*op, lhs, rhs, ctx),

            ExprKind::UnaryOp { op, operand } => self.emit_unaryop(*op, operand, ctx),

            ExprKind::Tuple(elems) => {
                let parts: Vec<String> =
                    elems.iter().map(|e| self.emit_expr(e, ctx)).collect();
                parts.join(", ")
            }

            ExprKind::Block(block) => self.emit_block_inline(block, ctx),

            ExprKind::Multicall {
                source,
                filter,
                param_name,
                param_type,
                body,
                ..
            } => self.emit_multicall(source, filter.as_deref(), param_name, param_type, body, ctx),
        }
    }

    fn emit_ident(&mut self, name: &str, ctx: EmitCtx) -> String {
        // Check param aliases (fn params → argument.N)
        if let Some(alias) = self.param_aliases.get(name) {
            return format!("({alias})");
        }

        // Check local expression inlining
        if let Some(expr) = self.local_exprs.get(name).cloned() {
            return self.emit_expr(&expr, ctx);
        }

        // Regular identifier — emit as command call
        format!("({name})")
    }

    fn resolve_call_name(&self, name: &str) -> String {
        // Check if this is a method call on a context parameter (e.g., dl.stop → d.stop)
        if let Some(dot_pos) = name.find('.') {
            let receiver = &name[..dot_pos];
            let method = &name[dot_pos + 1..];

            if let Some(prefix) = self.context_params.get(receiver) {
                return format!("{prefix}{method}");
            }
        }
        name.to_string()
    }

    fn emit_call(&mut self, name: &str, args: &[Expr], ctx: EmitCtx) -> String {
        match ctx {
            EmitCtx::TopLevel => {
                if args.is_empty() {
                    format!("{name} =")
                } else {
                    let arg_strs: Vec<String> = args
                        .iter()
                        .map(|a| match &a.kind {
                            ExprKind::StringLit(s) => s.clone(),
                            _ => self.emit_expr(a, EmitCtx::Nested),
                        })
                        .collect();
                    format!("{name} = {}", arg_strs.join(", "))
                }
            }
            EmitCtx::Nested => {
                if args.is_empty() {
                    format!("({name})")
                } else {
                    let arg_strs: Vec<String> = args
                        .iter()
                        .map(|a| self.emit_expr(a, EmitCtx::Nested))
                        .collect();
                    format!("({name}, {})", arg_strs.join(", "))
                }
            }
            EmitCtx::Quoted => {
                if args.is_empty() {
                    format!("{name}=")
                } else {
                    // In quoted context, string/int/bool literals are bare,
                    // but compound expressions (calls, idents) use Nested form
                    let arg_strs: Vec<String> = args
                        .iter()
                        .map(|a| match &a.kind {
                            ExprKind::StringLit(s) => s.clone(),
                            ExprKind::IntLit(n) => n.to_string(),
                            ExprKind::BoolLit(b) => {
                                if *b { "1" } else { "0" }.to_string()
                            }
                            _ => self.emit_expr(a, EmitCtx::Nested),
                        })
                        .collect();
                    format!("{name} = {}", arg_strs.join(", "))
                }
            }
        }
    }

    fn emit_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_block: Option<&Block>,
        ctx: EmitCtx,
    ) -> String {
        let cond_str = self.emit_condition(cond, ctx);

        if let Some(else_blk) = else_block {
            match ctx {
                EmitCtx::Nested => {
                    let then_str = self.emit_branch_body(then_block, ctx);
                    let else_str = self.emit_branch_body(else_blk, ctx);
                    format!("(branch, {cond_str}, {then_str}, {else_str})")
                }
                EmitCtx::Quoted => {
                    let q = self.escaped_quote();
                    self.quote_depth += 1;
                    let then_str = self.emit_branch_body(then_block, ctx);
                    let else_str = self.emit_branch_body(else_blk, ctx);
                    self.quote_depth -= 1;
                    format!("branch = {cond_str}, {q}{then_str}{q}, {q}{else_str}{q}")
                }
                _ => {
                    let then_str = self.emit_branch_body(then_block, ctx);
                    let else_str = self.emit_branch_body(else_blk, ctx);
                    format!("branch = {cond_str}, {then_str}, {else_str}")
                }
            }
        } else {
            let then_str = self.emit_branch_body(then_block, ctx);
            match ctx {
                EmitCtx::Nested => {
                    format!("(branch, {cond_str}, {then_str})")
                }
                _ => {
                    format!("branch = {cond_str}, {then_str}")
                }
            }
        }
    }

    fn emit_condition(&mut self, cond: &Expr, ctx: EmitCtx) -> String {
        match &cond.kind {
            ExprKind::Call { name, args } => {
                let resolved = self.resolve_call_name(name);
                match ctx {
                    EmitCtx::Quoted => {
                        // In quoted context, conditions use cmd= form
                        if args.is_empty() {
                            format!("{resolved}=")
                        } else {
                            let arg_strs: Vec<String> = args
                                .iter()
                                .map(|a| self.emit_expr(a, EmitCtx::Nested))
                                .collect();
                            format!("({resolved}, {})", arg_strs.join(", "))
                        }
                    }
                    _ => self.emit_expr(cond, EmitCtx::Nested),
                }
            }
            ExprKind::BinOp { .. } | ExprKind::UnaryOp { .. } => {
                // Compound conditions: wrap in quotes for branch
                match ctx {
                    EmitCtx::Quoted => {
                        let q = self.escaped_quote();
                        self.quote_depth += 1;
                        let inner = self.emit_expr(cond, EmitCtx::Nested);
                        self.quote_depth -= 1;
                        format!("{q}{inner}{q}")
                    }
                    _ => self.emit_expr(cond, EmitCtx::Nested),
                }
            }
            _ => self.emit_expr(cond, ctx),
        }
    }

    fn emit_branch_body(&mut self, block: &Block, ctx: EmitCtx) -> String {
        match ctx {
            EmitCtx::Nested => {
                let inner = self.emit_block_contents(block, EmitCtx::Nested);
                format!("(({inner}))")
            }
            EmitCtx::Quoted => {
                // Inside quoted branch arms, use quoted emission
                self.emit_block_contents(block, EmitCtx::Quoted)
            }
            _ => {
                let inner = self.emit_block_contents(block, ctx);
                format!("(({inner}))")
            }
        }
    }

    fn emit_block_contents(&mut self, block: &Block, ctx: EmitCtx) -> String {
        let mut parts = Vec::new();

        for stmt in &block.stmts {
            match &stmt.kind {
                StmtKind::Expr(e) => {
                    parts.push(self.emit_expr(e, ctx));
                }
                StmtKind::Let { name, value, .. } => {
                    self.local_exprs.insert(name.clone(), value.clone());
                }
            }
        }
        if let Some(tail) = &block.expr {
            parts.push(self.emit_expr(tail, ctx));
        }

        match ctx {
            EmitCtx::Quoted => parts.join(" ; "),
            _ => parts.join(", "),
        }
    }

    fn emit_block_inline(&mut self, block: &Block, ctx: EmitCtx) -> String {
        self.emit_block_contents(block, ctx)
    }

    fn emit_quoted_block(&mut self, block: &Block) -> String {
        self.quote_depth += 1;
        let inner = self.emit_block_contents(block, EmitCtx::Quoted);
        self.quote_depth -= 1;
        format!("\"{inner}\"")
    }

    fn emit_binop(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr, ctx: EmitCtx) -> String {
        let func = match op {
            BinOp::Add => "math.add",
            BinOp::Sub => "math.sub",
            BinOp::Mul => "math.mul",
            BinOp::Div => "math.div",
            BinOp::Mod => "math.mod",
            BinOp::Eq => "equal",
            BinOp::Ne => {
                let l = self.emit_expr(lhs, EmitCtx::Nested);
                let r = self.emit_expr(rhs, EmitCtx::Nested);
                return match ctx {
                    EmitCtx::Nested | EmitCtx::Quoted => {
                        format!("(not, (equal, {l}, {r}))")
                    }
                    _ => format!("not = (equal, {l}, {r})"),
                };
            }
            BinOp::Lt => "less",
            BinOp::Gt => "greater",
            BinOp::Le => {
                let l = self.emit_expr(lhs, EmitCtx::Nested);
                let r = self.emit_expr(rhs, EmitCtx::Nested);
                return match ctx {
                    EmitCtx::Nested | EmitCtx::Quoted => {
                        format!("(not, (greater, {l}, {r}))")
                    }
                    _ => format!("not = (greater, {l}, {r})"),
                };
            }
            BinOp::Ge => {
                let l = self.emit_expr(lhs, EmitCtx::Nested);
                let r = self.emit_expr(rhs, EmitCtx::Nested);
                return match ctx {
                    EmitCtx::Nested | EmitCtx::Quoted => {
                        format!("(not, (less, {l}, {r}))")
                    }
                    _ => format!("not = (less, {l}, {r})"),
                };
            }
            BinOp::And => "and",
            BinOp::Or => "or",
        };

        let l = self.emit_expr(lhs, EmitCtx::Nested);
        let r = self.emit_expr(rhs, EmitCtx::Nested);

        match ctx {
            EmitCtx::Nested | EmitCtx::Quoted => format!("({func}, {l}, {r})"),
            _ => format!("{func} = {l}, {r}"),
        }
    }

    fn emit_unaryop(&mut self, op: UnaryOp, operand: &Expr, ctx: EmitCtx) -> String {
        let inner = self.emit_expr(operand, EmitCtx::Nested);
        match op {
            UnaryOp::Not => match ctx {
                EmitCtx::Nested | EmitCtx::Quoted => format!("(not, {inner})"),
                _ => format!("not = {inner}"),
            },
            UnaryOp::Neg => match ctx {
                EmitCtx::Nested | EmitCtx::Quoted => format!("(math.sub, 0, {inner})"),
                _ => format!("math.sub = 0, {inner}"),
            },
        }
    }

    fn emit_multicall(
        &mut self,
        source: &MulticallSource,
        filter: Option<&Expr>,
        param_name: &str,
        param_type: &ContextType,
        body: &Block,
        ctx: EmitCtx,
    ) -> String {
        // The receiver-call prefix used to resolve column commands (`f.path` etc.)
        let prefix = Context::from_context_type(param_type).command_prefix();

        // Derive the real rtorrent multicall command and its leading positional
        // arguments (target [, filter]) from the source — never from the
        // closure parameter type alone.
        let (multicall_cmd, lead): (&str, Vec<String>) = match source {
            MulticallSource::View(view) => {
                let target = match &view.kind {
                    ExprKind::StringLit(s) => s.clone(),
                    _ => self.emit_expr(view, EmitCtx::Nested),
                };
                match filter {
                    // A view predicate lowers to d.multicall.filtered.
                    Some(pred) => {
                        let pred_str = self.emit_expr(pred, EmitCtx::Nested);
                        ("d.multicall.filtered", vec![target, pred_str])
                    }
                    None => ("d.multicall2", vec![target]),
                }
            }
            MulticallSource::Children { kind, .. } => {
                // The target is the current download's hash. rtorrent evaluates
                // `$d.hash=` to that hash inside the enclosing download context.
                let target = "$d.hash=".to_string();
                match kind {
                    ContextType::File => {
                        // f.multicall takes a glob filter slot; empty matches all.
                        let glob = match filter {
                            Some(g) => match &g.kind {
                                ExprKind::StringLit(s) => s.clone(),
                                _ => self.emit_expr(g, EmitCtx::Nested),
                            },
                            None => String::new(),
                        };
                        ("f.multicall", vec![target, glob])
                    }
                    ContextType::Peer => ("p.multicall", vec![target]),
                    ContextType::Tracker => ("t.multicall", vec![target]),
                    // Children sources are only File/Peer/Tracker (View handles
                    // Download); this arm is unreachable.
                    ContextType::Download => ("d.multicall2", vec![target]),
                }
            }
        };
        let lead = lead.join(", ");

        // Check if the body is simple enough for direct multicall columns
        if let Some(columns) = self.try_simple_multicall(body, param_name, prefix) {
            match ctx {
                EmitCtx::Nested => {
                    format!("({multicall_cmd}, {lead}, {})", columns.join(", "))
                }
                _ => {
                    format!("{multicall_cmd} = {lead}, {}", columns.join(", "))
                }
            }
        } else {
            // Complex body — auto-lift into anonymous method
            self.anon_counter += 1;
            let anon_name = format!("__rtcc_anon_{}", self.anon_counter);

            // Set up context param mapping for the closure body. The anon method
            // is emitted as its own top-level `method.insert`, so its body is
            // quoted at depth 1 regardless of how deeply nested this multicall is
            // — reset quote_depth so the escaping doesn't inherit the enclosing
            // context.
            let saved = self.save_state();
            self.quote_depth = 0;
            self.context_params
                .insert(param_name.to_string(), prefix.to_string());

            let body_str = self.emit_quoted_block(body);
            self.restore_state(saved);

            self.anon_methods.push(format!(
                "method.insert = {anon_name}, simple|private, {body_str}"
            ));

            match ctx {
                EmitCtx::Nested => {
                    format!("({multicall_cmd}, {lead}, {anon_name}=)")
                }
                _ => {
                    format!("{multicall_cmd} = {lead}, {anon_name}=")
                }
            }
        }
    }

    fn try_simple_multicall(
        &mut self,
        body: &Block,
        param_name: &str,
        prefix: &str,
    ) -> Option<Vec<String>> {
        // Simple case 1: body is a tail expression (tuple or single call)
        if body.stmts.is_empty() && let Some(tail) = &body.expr {
            return self.expr_to_multicall_columns(tail, param_name, prefix);
        }

        // Simple case 2: body is a sequence of simple call statements
        if body.expr.is_none() {
            let mut columns = Vec::new();
            for stmt in &body.stmts {
                match &stmt.kind {
                    StmtKind::Expr(expr) => {
                        if let Some(col) = self.expr_to_single_column(expr, param_name, prefix) {
                            columns.push(col);
                        } else {
                            return None;
                        }
                    }
                    _ => return None,
                }
            }
            if !columns.is_empty() {
                return Some(columns);
            }
        }

        None
    }

    fn expr_to_multicall_columns(
        &mut self,
        expr: &Expr,
        param_name: &str,
        prefix: &str,
    ) -> Option<Vec<String>> {
        match &expr.kind {
            ExprKind::Tuple(elems) => {
                let mut columns = Vec::new();
                for elem in elems {
                    columns.push(self.expr_to_single_column(elem, param_name, prefix)?);
                }
                Some(columns)
            }
            _ => {
                let col = self.expr_to_single_column(expr, param_name, prefix)?;
                Some(vec![col])
            }
        }
    }

    fn expr_to_single_column(
        &self,
        expr: &Expr,
        param_name: &str,
        prefix: &str,
    ) -> Option<String> {
        match &expr.kind {
            ExprKind::Call { name, args } => {
                if let Some(method) = name.strip_prefix(&format!("{param_name}.")) {
                    let full_name = format!("{prefix}{method}");
                    if args.is_empty() {
                        Some(format!("{full_name}="))
                    } else {
                        let mut arg_strs = Vec::new();
                        for a in args {
                            match &a.kind {
                                ExprKind::IntLit(n) => arg_strs.push(n.to_string()),
                                ExprKind::StringLit(s) => arg_strs.push(s.clone()),
                                ExprKind::BoolLit(b) => {
                                    arg_strs.push(if *b { "1" } else { "0" }.to_string())
                                }
                                _ => return None,
                            }
                        }
                        Some(format!("{full_name}={}", arg_strs.join(",")))
                    }
                } else if args.is_empty() {
                    Some(format!("{name}="))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

fn type_flag(ty: &Type) -> &'static str {
    match ty {
        Type::Value => "value",
        Type::Bool => "bool",
        Type::String => "string",
        Type::List => "list",
        Type::Void => "simple",
        Type::Tuple(_) => "list",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn compile(src: &str) -> String {
        let (tokens, _) = Lexer::new(src).lex();
        let (program, _) = Parser::new(tokens).parse();
        CodeGen::generate(&program)
    }

    #[test]
    fn codegen_const() {
        let out = compile(r#"priv const cfg.basedir: string = cat("/home/user/rtorrent/");"#);
        assert_eq!(
            out.trim(),
            r#"method.insert = cfg.basedir, private|const|string, (cat, "/home/user/rtorrent/")"#
        );
    }

    #[test]
    fn codegen_const_nested() {
        let out = compile(r#"priv const cfg.download: string = cat(cfg.basedir, "download/");"#);
        assert_eq!(
            out.trim(),
            r#"method.insert = cfg.download, private|const|string, (cat, (cfg.basedir), "download/")"#
        );
    }

    #[test]
    fn codegen_bare_call_string() {
        let out = compile(r#"network.port_range.set("50000-50000");"#);
        assert_eq!(out.trim(), "network.port_range.set = 50000-50000");
    }

    #[test]
    fn codegen_bare_call_bool() {
        let out = compile(r#"protocol.pex.set(false);"#);
        assert_eq!(out.trim(), "protocol.pex.set = 0");
    }

    #[test]
    fn codegen_bare_call_int() {
        let out = compile(r#"throttle.global_down.max_rate.set_kb(10000);"#);
        assert_eq!(out.trim(), "throttle.global_down.max_rate.set_kb = 10000");
    }

    #[test]
    fn codegen_bare_call_ident_arg() {
        let out = compile(
            r#"
            priv const cfg.session: string = cat("/tmp/session/");
            session.path.set(cfg.session);
        "#,
        );
        let lines: Vec<&str> = out.trim().lines().collect();
        assert_eq!(lines[1], "session.path.set = (cfg.session)");
    }

    #[test]
    fn codegen_schedule() {
        let out = compile(
            r#"
            #[schedule(delay = 10, interval = 10)]
            fn watch_start() -> void {
                load.start_verbose(cat(cfg.watch, "*.torrent"));
            }
        "#,
        );
        // The body lives in a real method; the schedule references it by name.
        assert!(
            out.contains(
                r#"method.insert = watch_start, simple, "load.start_verbose = (cat, (cfg.watch), \"*.torrent\")""#
            ),
            "output: {out}"
        );
        assert!(
            out.contains(r#"schedule2 = watch_start, 10, 10, "watch_start=""#),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_schedule_name_override() {
        let out = compile(
            r#"
            #[schedule("watch_key", delay = 5, interval = 60)]
            priv fn watcher() -> void {
                print("tick");
            }
        "#,
        );
        assert!(
            out.contains(r#"schedule2 = watch_key, 5, 60, "watcher=""#),
            "output: {out}"
        );
        assert!(
            out.contains("method.insert = watcher, simple|private,"),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_simple_multicall() {
        let out = compile(
            r#"
            fn test() -> void {
                view("main").each |dl: Download| -> (string, value) {
                    (dl.name(), dl.size_bytes())
                };
            }
        "#,
        );
        assert!(
            out.contains("d.multicall2 = main, d.name=, d.size_bytes="),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_view_filtered_multicall() {
        let out = compile(
            r#"
            fn test() -> void {
                view("seeding").filter(d.ratio() > 200).each |dl: Download| {
                    dl.stop();
                };
            }
        "#,
        );
        // A view predicate lowers to d.multicall.filtered with the predicate
        // as the second positional argument.
        assert!(
            out.contains("d.multicall.filtered = seeding, (greater, (d.ratio), 200), d.stop="),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_children_multicall_threads_hash() {
        let out = compile(
            r#"
            fn cleanup(dl: Download) -> void {
                dl.files().filter("*.txt").each |f: File| {
                    f.priority.set(0);
                };
                dl.peers().each |p: Peer| {
                    p.disconnect();
                };
            }
        "#,
        );
        // File iteration: target = $d.hash=, glob filter slot populated.
        assert!(
            out.contains("f.multicall = $d.hash=, *.txt, f.priority.set=0"),
            "output: {out}"
        );
        // Peer iteration: target = $d.hash=, no filter slot.
        assert!(
            out.contains("p.multicall = $d.hash=, p.disconnect="),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_children_empty_filter_slot() {
        let out = compile(
            r#"
            fn cleanup(dl: Download) -> void {
                dl.files().each |f: File| {
                    f.priority.set(0);
                };
            }
        "#,
        );
        // No .filter → empty glob slot (matches all): `$d.hash=, , f.priority.set=`.
        assert!(
            out.contains("f.multicall = $d.hash=, , f.priority.set=0"),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_nested_children_in_view() {
        let out = compile(
            r#"
            fn test() -> void {
                view("seeding").each |dl: Download| {
                    dl.files().each |f: File| {
                        f.priority.set(0);
                    };
                };
            }
        "#,
        );
        // Outer download loop auto-lifts; the inner file loop threads $d.hash=
        // inside the lifted body.
        assert!(out.contains("d.multicall2 = seeding,"), "output: {out}");
        assert!(out.contains("f.multicall = $d.hash="), "output: {out}");
    }

    #[test]
    fn codegen_event_handler() {
        let out = compile(
            r#"
            #[on(event.download.finished)]
            priv fn move_complete(dl: Download) {
                dl.save_full_session();
            }
        "#,
        );
        // The handler body is a real method; set_key references it by name.
        assert!(
            out.contains(r#"method.insert = move_complete, simple|private, "d.save_full_session=""#),
            "output: {out}"
        );
        assert!(
            out.contains(r#"method.set_key = event.download.finished, move_complete, "move_complete=""#),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_complex_multicall_autolifts() {
        let out = compile(
            r#"
            #[schedule(delay = 120, interval = 300)]
            fn ratio_check() -> void {
                view("seeding").each |dl: Download| {
                    if dl.complete() && dl.ratio() > 200 {
                        dl.stop();
                    }
                };
            }
        "#,
        );
        // Should auto-lift the complex closure body
        assert!(out.contains("method.insert = __rtcc_anon_"), "output: {out}");
        // The auto-lifted method should resolve dl. to d. (NOT leave as dl.)
        assert!(!out.contains("dl."), "dl. should be resolved to d.: {out}");
        assert!(out.contains("d.complete"), "output: {out}");
        assert!(out.contains("d.ratio"), "output: {out}");
        assert!(out.contains("d.stop"), "output: {out}");
        // Schedule should reference the ratio_check method by name
        assert!(
            out.contains(r#"schedule2 = ratio_check, 120, 300, "ratio_check=""#),
            "output: {out}"
        );
    }

    #[test]
    fn codegen_fn_with_local_var() {
        let out = compile(
            r#"
            priv fn test_fn(dl: Download) -> void {
                let target: string = cat("/data/", dl.custom1());
                dl.directory.set(target);
            }
        "#,
        );
        // `target` should be inlined as a cat expression, and dl. resolved to d.
        assert!(out.contains("d.directory.set"), "output: {out}");
        assert!(out.contains("cat"), "output: {out}");
        assert!(!out.contains("dl."), "dl. should resolve to d.: {out}");
    }

    #[test]
    fn codegen_operators() {
        let out = compile(
            r#"
            fn test(dl: Download) -> value {
                dl.ratio() + 100
            }
        "#,
        );
        assert!(out.contains("math.add"), "output: {out}");
    }

    #[test]
    fn codegen_quote_depth_escaping() {
        let out = compile(
            r#"
            priv fn test_fn(dl: Download) -> void {
                let target: string = cat("/data/", dl.custom1());
                execute.throw("mkdir", "-p", target);
                if dl.is_multi_file() {
                    execute.throw("mv", dl.base_path(), target);
                } else {
                    execute.throw("mv", cat(dl.directory(), "/", dl.name()), target);
                };
                dl.directory.set(target);
            }
        "#,
        );
        // Depth 1: strings in method body use \"...\"
        assert!(out.contains(r#"\"/data/\""#), "depth 1 escaping: {out}");
        // Depth 2: strings in branch arms use \\\"...\\\"
        assert!(out.contains(r#"\\\"/data/\\\""#), "depth 2 escaping: {out}");
        // The "/" separator in else branch at depth 2
        assert!(out.contains(r#"\\\"/\\\""#), "depth 2 slash escaping: {out}");
    }
}
