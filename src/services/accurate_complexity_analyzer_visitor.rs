// Included from accurate_complexity_analyzer.rs — NO use imports or #! attributes

/// AST visitor for calculating complexity metrics
struct ComplexityVisitor {
    cyclomatic: u32,
    cognitive: u32,
    nesting_level: u32,
    /// Deepest nesting reached. Callers used to approximate this as
    /// `cognitive / 3`, which is a derived guess, not a measurement.
    max_nesting: u32,
    function_name: Option<String>,
}

impl ComplexityVisitor {
    fn new() -> Self {
        Self {
            cyclomatic: 1, // Base complexity
            cognitive: 0,
            nesting_level: 0,
            max_nesting: 0,
            function_name: None,
        }
    }

    fn with_function_name(mut self, name: String) -> Self {
        self.function_name = Some(name);
        self
    }

    fn add_cyclomatic(&mut self, amount: u32) {
        self.cyclomatic += amount;
    }

    fn add_cognitive(&mut self, base: u32) {
        // Add base cognitive complexity plus nesting penalty
        // According to SonarSource spec, nesting adds extra cognitive load
        self.cognitive += base + self.nesting_level;
    }

    fn enter_nesting(&mut self) {
        self.nesting_level += 1;
        self.max_nesting = self.max_nesting.max(self.nesting_level);
    }

    fn exit_nesting(&mut self) {
        self.nesting_level = self.nesting_level.saturating_sub(1);
    }
}

impl ComplexityVisitor {
    fn visit_if_expr(&mut self, if_expr: &syn::ExprIf) {
        self.add_cyclomatic(1);
        self.add_cognitive(1);

        self.visit_expr(&if_expr.cond);
        self.enter_nesting();
        for stmt in &if_expr.then_branch.stmts {
            self.visit_stmt(stmt);
        }
        self.exit_nesting();

        if let Some((_, else_expr)) = &if_expr.else_branch {
            self.visit_else_branch(else_expr);
        }
    }

    fn visit_else_branch(&mut self, else_expr: &Expr) {
        match else_expr {
            Expr::If(_) => self.visit_expr(else_expr),
            _ => {
                self.enter_nesting();
                self.visit_expr(else_expr);
                self.exit_nesting();
            }
        }
    }

    fn visit_match_expr(&mut self, match_expr: &syn::ExprMatch) {
        self.add_cognitive(1);
        self.visit_expr(&match_expr.expr);

        if is_pure_lookup_match(match_expr) {
            self.add_cyclomatic(1);
        } else {
            let non_wild_arms = match_expr
                .arms
                .iter()
                .filter(|arm| !matches!(arm.pat, syn::Pat::Wild(_)))
                .count();
            let guard_count = match_expr
                .arms
                .iter()
                .filter(|arm| arm.guard.is_some())
                .count();
            if non_wild_arms > 0 || guard_count == 0 {
                self.add_cyclomatic(non_wild_arms.max(1).min(u32::MAX as usize) as u32);
            }
            for arm in &match_expr.arms {
                if let Some((_, guard)) = &arm.guard {
                    self.add_cyclomatic(1);
                    self.add_cognitive(1);
                    self.visit_expr(guard);
                }
            }
        }

        self.enter_nesting();
        for arm in &match_expr.arms {
            self.visit_expr(&arm.body);
        }
        self.exit_nesting();
    }

    fn visit_loop_body_stmts(&mut self, stmts: &[Stmt]) {
        self.add_cyclomatic(1);
        self.add_cognitive(1);
        self.enter_nesting();
        for stmt in stmts {
            self.visit_stmt(stmt);
        }
        self.exit_nesting();
    }

    fn check_recursive_call(&mut self, call: &syn::ExprCall) {
        let is_recursive = matches!(
            call.func.as_ref(),
            Expr::Path(path) if path.path.segments.last()
                .map(|seg| self.function_name.as_ref().is_some_and(|name| seg.ident == name))
                .unwrap_or(false)
        );
        if is_recursive {
            self.add_cognitive(1);
        }
    }
}

impl<'ast> Visit<'ast> for ComplexityVisitor {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::If(if_expr) => self.visit_if_expr(if_expr),
            Expr::Match(match_expr) => self.visit_match_expr(match_expr),
            Expr::While(w) => {
                self.visit_expr(&w.cond);
                self.visit_loop_body_stmts(&w.body.stmts);
            }
            Expr::ForLoop(f) => {
                self.visit_expr(&f.expr);
                self.visit_loop_body_stmts(&f.body.stmts);
            }
            Expr::Loop(l) => self.visit_loop_body_stmts(&l.body.stmts),
            Expr::Binary(bin) => {
                use syn::BinOp;
                if matches!(bin.op, BinOp::And(_) | BinOp::Or(_)) {
                    self.add_cyclomatic(1);
                    self.add_cognitive(1);
                }
                syn::visit::visit_expr(self, expr);
            }
            // GH-573: `?` is error propagation, not a McCabe decision point.
            // Counting it inflated cyclomatic for idiomatic Rust (e.g.
            // `format_as_text`: 46 here vs 19 from the per-file gate analyzer)
            // and diverged from the analyzer the pre-commit gate enforces.
            // Standard cyclomatic/cognitive definitions don't count `?`.
            Expr::Try(_) => syn::visit::visit_expr(self, expr),
            Expr::Break(_) | Expr::Continue(_) => {
                self.add_cognitive(1);
                syn::visit::visit_expr(self, expr);
            }
            Expr::Return(_) => {
                if self.nesting_level > 0 {
                    self.add_cognitive(1);
                }
                syn::visit::visit_expr(self, expr);
            }
            Expr::Call(call) => {
                self.check_recursive_call(call);
                syn::visit::visit_expr(self, expr);
            }
            _ => syn::visit::visit_expr(self, expr),
        }
    }

    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        syn::visit::visit_stmt(self, stmt);
    }
}

/// GH-2849: Complete `syn::visit::Visit` check verifying an arm body is a
/// single pure value/return expression with zero nested control flow (`if`,
/// `match`, loops, closures, `&&`/`||`, `unsafe`, `?`, or multi-statement blocks).
struct PureLookupCheck {
    pure: bool,
}

fn is_impure_expr(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::If(_)
            | Expr::Match(_)
            | Expr::While(_)
            | Expr::ForLoop(_)
            | Expr::Loop(_)
            | Expr::Closure(_)
            | Expr::Async(_)
            | Expr::Unsafe(_)
            | Expr::TryBlock(_)
            | Expr::Const(_)
            | Expr::Try(_)
            | Expr::Break(_)
            | Expr::Continue(_)
            | Expr::Yield(_)
    ) || matches!(
        expr,
        Expr::Binary(bin) if matches!(bin.op, syn::BinOp::And(_) | syn::BinOp::Or(_))
    )
}

impl PureLookupCheck {
    fn check_block<'ast>(&mut self, block: &'ast syn::Block) {
        if block.stmts.len() > 1 {
            self.pure = false;
            return;
        }
        match block.stmts.first() {
            None | Some(Stmt::Macro(_)) => {}
            Some(Stmt::Expr(e, _)) => self.visit_expr(e),
            Some(_) => self.pure = false,
        }
    }
}

impl<'ast> Visit<'ast> for PureLookupCheck {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        if !self.pure {
            return;
        }
        if is_impure_expr(expr) {
            self.pure = false;
        } else if let Expr::Block(b) = expr {
            self.check_block(&b.block);
        } else {
            syn::visit::visit_expr(self, expr);
        }
    }
}

fn is_pure_lookup_arm_expr(expr: &Expr) -> bool {
    let mut check = PureLookupCheck { pure: true };
    check.visit_expr(expr);
    check.pure
}

fn is_pure_lookup_match(match_expr: &syn::ExprMatch) -> bool {
    !match_expr.arms.is_empty()
        && match_expr
            .arms
            .iter()
            .all(|arm| arm.guard.is_none() && is_pure_lookup_arm_expr(&arm.body))
}
