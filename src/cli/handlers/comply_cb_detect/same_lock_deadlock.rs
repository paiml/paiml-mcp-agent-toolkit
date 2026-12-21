#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-1227: Same-Lock Self-Deadlock Detection (LAB, #2678).
//!
//! Contract: `contracts/deadlock-divzero-safety-v1.yaml`.
//! Hardened per adversarial fable52 audit:
//! - Requires zero-arg blocking lock calls (`.read()`, `.write()`, `.lock()`,
//!   `.blocking_read()`, `.blocking_write()`) on `self.<field>` (rejects
//!   `AsyncWriteExt::write(buf)`, `Read::read(buf)`, and non-blocking `try_*`).
//! - Uses `must-acquire` callee summaries (unconditional top-level statements)
//!   with cycle-safe transitive expansion (depth <= 3) to avoid conditional FPs.
//! - Handles both `async fn` and sync `fn`, nested `{ ... }` block scopes,
//!   explicit `drop(g)` / `mem::drop(g)`, and scrutinee temporaries (`match`,
//!   `if let`, `for`), while ignoring `let _ = ...`, immediate `.clone()`/`.len()`,
//!   and closures / `tokio::spawn(async move { ... })`.

use super::types::{CbPatternViolation, Severity};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, Expr, ExprCall, ExprMethodCall, ImplItem, ImplItemFn, Item, ItemImpl, Pat,
    Stmt,
};

/// Blocking lock acquisition kind on a single `self.<field>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LockKind {
    Read,
    Write,
    Mutex,
}

/// Decision kernel: whether holding `held` on `self.<field>` deadlocks when a
/// callee unconditionally acquires `callee` on the same `self.<field>`.
#[must_use]
#[provable_contracts_macros::contract(
    "deadlock-divzero-safety-v1.yaml",
    equation = "same_lock_conflict_soundness"
)]
pub fn same_lock_conflicts(held: LockKind, callee: LockKind) -> bool {
    matches!(
        (held, callee),
        (LockKind::Write, LockKind::Read | LockKind::Write)
            | (LockKind::Mutex, LockKind::Mutex)
            | (LockKind::Read, LockKind::Write)
    )
}

/// Decision kernel: release a named guard from the live-guard map on `drop(g)`.
#[provable_contracts_macros::contract(
    "deadlock-divzero-safety-v1.yaml",
    equation = "lock_scope_release_soundness"
)]
pub fn release_guard_from_scope(
    live: &mut HashMap<String, (String, LockKind)>,
    guard_name: &str,
) -> bool {
    live.remove(guard_name).is_some()
}

/// Scan production Rust files under `project_path` for `CB-1227` same-lock self-deadlocks.
#[must_use]
pub fn detect_cb1227_same_lock_deadlocks(project_path: &Path) -> Vec<CbPatternViolation> {
    use rayon::prelude::*;
    let src_dir = project_path.join("src");
    let root = if src_dir.is_dir() {
        src_dir
    } else {
        project_path.to_path_buf()
    };
    let mut files = Vec::new();
    collect_prod_rs(&root, &mut files);
    files.sort();
    files
        .par_iter()
        .flat_map(|path| {
            let Ok(content) = fs::read_to_string(path) else {
                return Vec::new();
            };
            let rel = path
                .strip_prefix(project_path)
                .unwrap_or(path)
                .to_string_lossy()
                .to_string();
            detect_cb1227_in_source(&rel, &content)
        })
        .collect()
}

/// Detect `CB-1227` same-lock self-deadlocks in a single Rust source string.
#[must_use]
pub fn detect_cb1227_in_source(file: &str, source: &str) -> Vec<CbPatternViolation> {
    let Ok(ast) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut violations = Vec::new();
    collect_impls_in_items(&ast.items, file, source, &mut violations);
    violations
}

fn collect_impls_in_items(
    items: &[Item],
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    for item in items {
        collect_impls_in_item(item, file, source, out);
    }
}

fn collect_impls_in_item(item: &Item, file: &str, source: &str, out: &mut Vec<CbPatternViolation>) {
    match item {
        Item::Impl(item_impl) => analyze_non_test_impl(item_impl, file, source, out),
        Item::Mod(item_mod) => collect_impls_in_mod(item_mod, file, source, out),
        _ => {}
    }
}

fn analyze_non_test_impl(
    item_impl: &ItemImpl,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    if !has_test_attr(&item_impl.attrs) {
        analyze_impl_block(item_impl, file, source, out);
    }
}

fn collect_impls_in_mod(
    item_mod: &syn::ItemMod,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    if !has_test_attr(&item_mod.attrs) {
        if let Some((_, sub_items)) = &item_mod.content {
            collect_impls_in_items(sub_items, file, source, out);
        }
    }
}

fn analyze_impl_block(
    item_impl: &ItemImpl,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    let methods: Vec<&ImplItemFn> = item_impl
        .items
        .iter()
        .filter_map(|it| match it {
            ImplItem::Fn(f) if !has_test_attr(&f.attrs) => Some(f),
            _ => None,
        })
        .collect();

    // Pass 1: unconditional (must-acquire) lock acquisitions & direct self-calls per method
    let mut direct_locks: HashMap<String, Vec<(String, LockKind)>> = HashMap::new();
    let mut direct_calls: HashMap<String, Vec<String>> = HashMap::new();
    for m in &methods {
        let name = m.sig.ident.to_string();
        let (locks, calls) = summarize_method_must_locks(&m.block);
        direct_locks.insert(name.clone(), locks);
        direct_calls.insert(name, calls);
    }

    // Pass 2: live-guard tracking across each method body
    for m in &methods {
        let caller = m.sig.ident.to_string();
        let mut live = HashMap::new();
        let mut ctx = DeadlockCtx {
            file,
            source,
            caller: &caller,
            direct_locks: &direct_locks,
            direct_calls: &direct_calls,
            out,
        };
        check_block_for_deadlocks(&m.block, &mut live, &mut ctx);
    }
}

struct DeadlockCtx<'a> {
    file: &'a str,
    source: &'a str,
    caller: &'a str,
    direct_locks: &'a HashMap<String, Vec<(String, LockKind)>>,
    direct_calls: &'a HashMap<String, Vec<String>>,
    out: &'a mut Vec<CbPatternViolation>,
}

fn summarize_method_must_locks(block: &Block) -> (Vec<(String, LockKind)>, Vec<String>) {
    let mut locks = Vec::new();
    let mut calls = Vec::new();
    for stmt in &block.stmts {
        collect_stmt_must_locks(stmt, &mut locks, &mut calls);
    }
    (locks, calls)
}

fn collect_stmt_must_locks(
    stmt: &Stmt,
    locks: &mut Vec<(String, LockKind)>,
    calls: &mut Vec<String>,
) {
    let expr = match stmt {
        Stmt::Local(local) => local.init.as_ref().map(|init| &*init.expr),
        Stmt::Expr(expr, _) => Some(expr),
        _ => None,
    };
    if let Some(expr) = expr {
        if let Some(acq) = extract_self_field_lock(expr) {
            locks.push(acq);
        }
        collect_direct_self_calls_expr(expr, calls);
    }
}

fn callee_must_locks(
    callee: &str,
    direct_locks: &HashMap<String, Vec<(String, LockKind)>>,
    direct_calls: &HashMap<String, Vec<String>>,
    depth: usize,
    visited: &mut HashSet<String>,
) -> Vec<(String, LockKind)> {
    if depth == 0 || !visited.insert(callee.to_string()) {
        return Vec::new();
    }
    let mut acc = direct_locks.get(callee).cloned().unwrap_or_default();
    if let Some(sub_calls) = direct_calls.get(callee) {
        for sub in sub_calls {
            acc.extend(callee_must_locks(
                sub,
                direct_locks,
                direct_calls,
                depth - 1,
                visited,
            ));
        }
    }
    acc
}

fn check_block_for_deadlocks(
    block: &Block,
    live: &mut HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    let mut scoped_live = live.clone();
    for stmt in &block.stmts {
        check_stmt_for_deadlocks(stmt, &mut scoped_live, ctx);
    }
}

fn check_stmt_for_deadlocks(
    stmt: &Stmt,
    live: &mut HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    match stmt {
        Stmt::Local(local) => handle_local_lock_binding(local, live, ctx),
        Stmt::Expr(expr, _) => handle_expr_stmt_deadlock(expr, live, ctx),
        _ => {}
    }
}

fn handle_local_lock_binding(
    local: &syn::Local,
    live: &mut HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    let Some(init) = &local.init else {
        return;
    };
    check_expr_for_deadlocks(&init.expr, live, ctx);
    if let (Some(guard_name), Some(acq)) = (
        pat_ident_non_discard(&local.pat),
        extract_live_guard_init(&init.expr),
    ) {
        live.insert(guard_name, acq);
    }
}

fn handle_expr_stmt_deadlock(
    expr: &Expr,
    live: &mut HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    if let Some(dropped) = extract_drop_arg(expr) {
        release_guard_from_scope(live, &dropped);
    } else {
        check_expr_for_deadlocks(expr, live, ctx);
    }
}

fn check_expr_for_deadlocks(
    expr: &Expr,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    match expr {
        // Ignore closures and `async move { ... }` (spawned tasks do not run inline)
        Expr::Closure(_) | Expr::Async(_) => {}
        Expr::Block(b) => check_scoped_block(&b.block, live, ctx),
        Expr::If(_) | Expr::Match(_) => check_branch_deadlock(expr, live, ctx),
        Expr::ForLoop(_) | Expr::While(_) | Expr::Loop(_) => {
            check_loop_deadlock(expr, live, ctx);
        }
        _ => check_leaf_self_calls(expr, live, ctx),
    }
}

fn check_branch_deadlock(
    expr: &Expr,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    match expr {
        Expr::If(eif) => check_if_deadlock(eif, live, ctx),
        Expr::Match(ematch) => check_match_deadlock(ematch, live, ctx),
        _ => {}
    }
}

fn check_loop_deadlock(
    expr: &Expr,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    match expr {
        Expr::ForLoop(efor) => check_for_deadlock(efor, live, ctx),
        Expr::While(ew) => check_while_deadlock(ew, live, ctx),
        Expr::Loop(el) => check_scoped_block(&el.body, live, ctx),
        _ => {}
    }
}

fn check_scoped_block(
    block: &Block,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    let mut inner = live.clone();
    check_block_for_deadlocks(block, &mut inner, ctx);
}

fn with_scrutinee_lock(
    live: &HashMap<String, (String, LockKind)>,
    scrutinee: &Expr,
) -> HashMap<String, (String, LockKind)> {
    let mut inner = live.clone();
    if let Some(acq) = extract_self_field_lock(scrutinee) {
        inner.insert("__scrutinee".into(), acq);
    }
    inner
}

fn check_if_deadlock(
    eif: &syn::ExprIf,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    check_expr_for_deadlocks(&eif.cond, live, ctx);
    let mut then_live = match &*eif.cond {
        Expr::Let(elet) => with_scrutinee_lock(live, &elet.expr),
        _ => live.clone(),
    };
    check_block_for_deadlocks(&eif.then_branch, &mut then_live, ctx);
    if let Some((_, else_expr)) = &eif.else_branch {
        check_expr_for_deadlocks(else_expr, live, ctx);
    }
}

fn check_match_deadlock(
    ematch: &syn::ExprMatch,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    check_expr_for_deadlocks(&ematch.expr, live, ctx);
    let arm_live = with_scrutinee_lock(live, &ematch.expr);
    for arm in &ematch.arms {
        check_expr_for_deadlocks(&arm.body, &arm_live, ctx);
    }
}

fn check_for_deadlock(
    efor: &syn::ExprForLoop,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    check_expr_for_deadlocks(&efor.expr, live, ctx);
    let mut body_live = with_scrutinee_lock(live, &efor.expr);
    check_block_for_deadlocks(&efor.body, &mut body_live, ctx);
}

fn check_while_deadlock(
    ew: &syn::ExprWhile,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    check_expr_for_deadlocks(&ew.cond, live, ctx);
    check_scoped_block(&ew.body, live, ctx);
}

fn check_leaf_self_calls(
    expr: &Expr,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    let mut calls = Vec::new();
    collect_direct_self_calls_expr(expr, &mut calls);
    for callee in calls {
        report_if_conflicts(&callee, live, ctx);
    }
}

fn report_if_conflicts(
    callee: &str,
    live: &HashMap<String, (String, LockKind)>,
    ctx: &mut DeadlockCtx<'_>,
) {
    if live.is_empty() {
        return;
    }
    let mut visited = HashSet::new();
    let callee_locks =
        callee_must_locks(callee, ctx.direct_locks, ctx.direct_calls, 3, &mut visited);
    for (guard_name, (held_field, held_kind)) in live {
        for (callee_field, callee_kind) in &callee_locks {
            if held_field == callee_field && same_lock_conflicts(*held_kind, *callee_kind) {
                let needle = format!("self.{callee}(");
                let line = find_line(ctx.source, &needle);
                ctx.out.push(CbPatternViolation {
                    pattern_id: "CB-1227".to_string(),
                    file: ctx.file.to_string(),
                    line,
                    description: format!(
                        "Same-lock self-deadlock: `{}` holds {:?} guard `{}` on `self.{}` while calling `self.{}()` which acquires {:?}",
                        ctx.caller, held_kind, guard_name, held_field, callee, callee_kind
                    ),
                    severity: Severity::Warning,
                });
                return;
            }
        }
    }
}

/// Extract `(field_name, LockKind)` when an initializer produces a live lock guard
/// (rejecting immediate value extractions like `.read().await.clone()` or `.len()`).
fn extract_live_guard_init(expr: &Expr) -> Option<(String, LockKind)> {
    match expr {
        Expr::Await(a) => extract_direct_lock_call(&a.base),
        Expr::Try(t) => extract_live_guard_init(&t.expr),
        Expr::MethodCall(mc) => {
            let name = mc.method.to_string();
            if matches!(name.as_str(), "unwrap" | "expect" | "unwrap_or_else") {
                extract_live_guard_init(&mc.receiver)
            } else {
                extract_direct_lock_call(expr)
            }
        }
        _ => None,
    }
}

/// Extract `(field_name, LockKind)` from any expression containing a zero-arg lock call on `self.<field>`.
fn extract_self_field_lock(expr: &Expr) -> Option<(String, LockKind)> {
    let mut finder = SelfLockFinder { found: None };
    finder.visit_expr(expr);
    finder.found
}

fn extract_direct_lock_call(expr: &Expr) -> Option<(String, LockKind)> {
    let Expr::MethodCall(mc) = expr else {
        return None;
    };
    if !mc.args.is_empty() {
        return None;
    }
    let kind = match mc.method.to_string().as_str() {
        "read" | "blocking_read" => LockKind::Read,
        "write" | "blocking_write" => LockKind::Write,
        "lock" | "blocking_lock" => LockKind::Mutex,
        _ => return None,
    };
    let field = extract_self_field_name(&mc.receiver)?;
    Some((field, kind))
}

fn extract_self_field_name(expr: &Expr) -> Option<String> {
    let Expr::Field(ef) = expr else {
        return None;
    };
    let Expr::Path(base) = &*ef.base else {
        return None;
    };
    if !base.path.is_ident("self") {
        return None;
    }
    match &ef.member {
        syn::Member::Named(id) => Some(id.to_string()),
        syn::Member::Unnamed(_) => None,
    }
}

struct SelfLockFinder {
    found: Option<(String, LockKind)>,
}

impl<'ast> Visit<'ast> for SelfLockFinder {
    fn visit_expr_closure(&mut self, _node: &'ast syn::ExprClosure) {}
    fn visit_expr_async(&mut self, _node: &'ast syn::ExprAsync) {}
    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if self.found.is_some() {
            return;
        }
        if let Some(acq) = extract_direct_lock_call(&Expr::MethodCall(node.clone())) {
            self.found = Some(acq);
            return;
        }
        visit::visit_expr_method_call(self, node);
    }
}

fn collect_direct_self_calls_expr(expr: &Expr, out: &mut Vec<String>) {
    struct SelfCallFinder<'a>(&'a mut Vec<String>);
    impl<'ast> Visit<'ast> for SelfCallFinder<'_> {
        fn visit_expr_closure(&mut self, _node: &'ast syn::ExprClosure) {}
        fn visit_expr_async(&mut self, _node: &'ast syn::ExprAsync) {}
        fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
            if let Expr::Path(p) = &*node.receiver {
                if p.path.is_ident("self") {
                    self.0.push(node.method.to_string());
                }
            }
            visit::visit_expr_method_call(self, node);
        }
    }
    SelfCallFinder(out).visit_expr(expr);
}

fn pat_ident_non_discard(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Ident(id) => {
            let s = id.ident.to_string();
            (s != "_" && !s.starts_with('_')).then_some(s)
        }
        Pat::Type(pt) => pat_ident_non_discard(&pt.pat),
        _ => None,
    }
}

fn extract_drop_arg(expr: &Expr) -> Option<String> {
    let Expr::Call(ExprCall { func, args, .. }) = expr else {
        return None;
    };
    let Expr::Path(p) = &**func else {
        return None;
    };
    if p.path.segments.last()?.ident != "drop" || args.len() != 1 {
        return None;
    }
    if let Expr::Path(arg_p) = args.first()? {
        return arg_p.path.get_ident().map(ToString::to_string);
    }
    None
}

fn find_line(source: &str, needle: &str) -> usize {
    source
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains(needle))
        .map_or(1, |(i, _)| i + 1)
}

fn has_test_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        if attr.path().is_ident("test") {
            return true;
        }
        if attr.path().is_ident("cfg") {
            let mut found = false;
            let _ = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("test") {
                    found = true;
                }
                Ok(())
            });
            return found;
        }
        false
    })
}

fn is_ignored_dir(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    matches!(
        name,
        ".git" | "target" | "tests" | "benches" | "examples" | "fixtures" | ".pmat"
    )
}

fn is_prod_rs_file(path: &Path) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("rs") {
        return false;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    !name.ends_with("_tests.rs")
        && !name.ends_with("_test.rs")
        && !name.starts_with("tests_")
        && name != "tests.rs"
}

fn collect_prod_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && !is_ignored_dir(&path) {
            collect_prod_rs(&path, out);
        } else if is_prod_rs_file(&path) {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cb1227_planted_alert_manager_deadlock_red_green() {
        let buggy = r#"
            impl AlertManager {
                pub async fn update_metric(&self, name: String, value: f64) {
                    let mut metrics = self.metric_values.write().await;
                    metrics.insert(name.clone(), value);
                    self.evaluate_rules_for_metric(&name).await;
                }
                async fn evaluate_rules_for_metric(&self, name: &str) {
                    let metrics = self.metric_values.read().await;
                    let _ = metrics.get(name);
                }
            }
        "#;
        let red = detect_cb1227_in_source("src/tdg/alerts_manager.rs", buggy);
        assert_eq!(red.len(), 1, "planted Wave 1 deadlock must fire: {red:?}");
        assert_eq!(red[0].pattern_id, "CB-1227");

        let fixed = r#"
            impl AlertManager {
                pub async fn update_metric(&self, name: String, value: f64) {
                    {
                        let mut metrics = self.metric_values.write().await;
                        metrics.insert(name.clone(), value);
                    }
                    self.evaluate_rules_for_metric(&name).await;
                }
                async fn evaluate_rules_for_metric(&self, name: &str) {
                    let metrics = self.metric_values.read().await;
                    let _ = metrics.get(name);
                }
            }
        "#;
        assert!(
            detect_cb1227_in_source("src/tdg/alerts_manager.rs", fixed).is_empty(),
            "scoped drop must clear CB-1227"
        );
    }

    #[test]
    fn cb1227_fable52_false_positive_and_scrutinee_controls() {
        // Explicit drop, different fields, let _ discard, .clone() extraction, AsyncWriteExt::write(buf), spawn
        let safe = r#"
            impl SafeSvc {
                async fn ok_drop(&self) {
                    let g = self.a.write().await;
                    drop(g);
                    self.reads_a().await;
                }
                async fn ok_diff_field(&self) {
                    let g = self.a.write().await;
                    self.reads_b().await;
                    drop(g);
                }
                async fn ok_discard_and_clone(&self) {
                    let _ = self.a.write().await;
                    let v = self.a.read().await.clone();
                    let _ = self.writer.write(b"hi").await;
                    self.reads_a().await;
                }
                async fn reads_a(&self) { let _g = self.a.read().await; }
                async fn reads_b(&self) { let _g = self.b.read().await; }
            }
        "#;
        assert!(detect_cb1227_in_source("src/safe.rs", safe).is_empty());

        // Scrutinee temporary guard inside match arm
        let scrutinee_bug = r#"
            impl MatchBug {
                async fn bad(&self) {
                    match self.data.write().await.get("k") {
                        Some(_) => self.helper().await,
                        None => {}
                    }
                }
                async fn helper(&self) {
                    let g = self.data.read().await;
                    let _ = g.len();
                }
            }
        "#;
        assert_eq!(detect_cb1227_in_source("src/m.rs", scrutinee_bug).len(), 1);
    }

    #[test]
    fn cb1227_decision_kernel_conflict_table() {
        assert!(same_lock_conflicts(LockKind::Write, LockKind::Read));
        assert!(same_lock_conflicts(LockKind::Write, LockKind::Write));
        assert!(same_lock_conflicts(LockKind::Mutex, LockKind::Mutex));
        assert!(same_lock_conflicts(LockKind::Read, LockKind::Write));
        assert!(!same_lock_conflicts(LockKind::Read, LockKind::Read));
    }
}
