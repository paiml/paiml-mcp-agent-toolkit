#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-1228: AST Float Division-by-Zero Detection (LAB, #2678).
//!
//! Contract: `contracts/deadlock-divzero-safety-v1.yaml`.
//! Hardened per adversarial fable52 audit:
//! - Scoped to `.len()` / `.count()` provenance (direct calls AND local aliases
//!   like `let total = all_items.len(); ... / total as f64`) plus `/=` assignments.
//! - Recognizes dominating zero-guards: `.max(1)` / `.max(1.0)` (inline or on
//!   binding), `== 0` / `!= 0` / `> 0` / `>= 1` / `0 < x` / `is_empty()` in
//!   enclosing `if` conditions or earlier early-return/continue/`bail!`/`ensure!`
//!   guards, and `for _ in &items` loop-invariant non-empty collections.
//! - Does NOT alter `CB-528` (no double-reporting or `CB-1226` rate shift).

use super::types::{CbPatternViolation, Severity};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use syn::{
    Attribute, BinOp, Block, Expr, ExprBinary, ExprCast, ExprIf, ExprMacro, ExprMethodCall,
    ImplItem, Item, Pat, Stmt, UnOp,
};

/// Denominator zero-guard classification matching `Theorems.Comply.DeadlockDivZero.DivGuard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DivGuard {
    None,
    MaxOne,
    PositiveCheck,
    NonZeroCheck,
    EarlyReturnZero,
    LoopInvariant,
}

/// Decision kernel: whether a denominator guard guarantees non-zero.
#[must_use]
#[provable_contracts_macros::contract(
    "deadlock-divzero-safety-v1.yaml",
    equation = "divzero_guard_lattice"
)]
pub fn is_denom_guarded(guard: DivGuard) -> bool {
    !matches!(guard, DivGuard::None)
}

/// Decision kernel: whether an expression is clamped to a positive literal lower
/// bound, as in `.max(1)`, `.max(1.0)` or `.clamp(1, hi)`.
#[must_use]
#[provable_contracts_macros::contract(
    "deadlock-divzero-safety-v1.yaml",
    equation = "max_one_strictly_positive"
)]
pub fn is_max_one_guard(expr: &Expr) -> bool {
    match expr {
        Expr::MethodCall(mc) => is_clamping_method_call(mc),
        Expr::Cast(ExprCast { expr: inner, .. }) => is_max_one_guard(inner),
        Expr::Paren(p) => is_max_one_guard(&p.expr),
        _ => false,
    }
}

fn is_clamping_method_call(mc: &ExprMethodCall) -> bool {
    let is_clamp =
        (mc.method == "max" && mc.args.len() == 1) || (mc.method == "clamp" && mc.args.len() == 2);
    is_clamp && mc.args.first().is_some_and(is_positive_numeric_lit)
}

/// Scan production Rust files under `project_path` for `CB-1228` unguarded `.len()`/`.count()` divisions.
#[must_use]
pub fn detect_cb1228_float_div_zero(project_path: &Path) -> Vec<CbPatternViolation> {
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
            detect_cb1228_in_source(&rel, &content)
        })
        .collect()
}

/// Detect `CB-1228` unguarded `.len()`/`.count()` divisions in a single Rust source string.
#[must_use]
pub fn detect_cb1228_in_source(file: &str, source: &str) -> Vec<CbPatternViolation> {
    let Ok(ast) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    scan_items(&ast.items, file, &mut FnFinder::new(source), &mut out);
    out
}

fn scan_items(
    items: &[Item],
    file: &str,
    source: &mut FnFinder,
    out: &mut Vec<CbPatternViolation>,
) {
    for item in items {
        scan_item(item, file, source, out);
    }
}

fn scan_item(item: &Item, file: &str, source: &mut FnFinder, out: &mut Vec<CbPatternViolation>) {
    match item {
        Item::Fn(f) => scan_non_test_fn(f, file, source, out),
        Item::Impl(imp) => scan_impl_items(imp, file, source, out),
        Item::Mod(m) => scan_mod_items(m, file, source, out),
        _ => {}
    }
}

fn scan_non_test_fn(
    f: &syn::ItemFn,
    file: &str,
    source: &mut FnFinder,
    out: &mut Vec<CbPatternViolation>,
) {
    if !has_test_attr(&f.attrs) {
        check_fn_body(&f.sig.ident, &f.block, file, source, out);
    }
}

fn scan_mod_items(
    m: &syn::ItemMod,
    file: &str,
    source: &mut FnFinder,
    out: &mut Vec<CbPatternViolation>,
) {
    if !has_test_attr(&m.attrs) {
        if let Some((_, sub)) = &m.content {
            scan_items(sub, file, source, out);
        }
    }
}

fn scan_impl_items(
    imp: &syn::ItemImpl,
    file: &str,
    source: &mut FnFinder,
    out: &mut Vec<CbPatternViolation>,
) {
    if has_test_attr(&imp.attrs) {
        return;
    }
    for it in &imp.items {
        if let ImplItem::Fn(m) = it {
            if !has_test_attr(&m.attrs) {
                check_fn_body(&m.sig.ident, &m.block, file, source, out);
            }
        }
    }
}

fn check_fn_body(
    name: &syn::Ident,
    block: &Block,
    file: &str,
    source: &mut FnFinder,
    out: &mut Vec<CbPatternViolation>,
) {
    let (body, lines_before) = source.next_fn(&name.to_string());
    let mut found = Vec::new();
    check_block(block, &mut DivState::default(), file, body, &mut found);
    for mut violation in found {
        violation.line += lines_before;
        out.push(violation);
    }
}

/// Finds the text of the functions. The syntax tree carries no lines, so the line of a division
/// is searched, and a search in the whole file finds the same words in an earlier function.
struct FnFinder<'a> {
    source: &'a str,
    /// Where the last function was found. The tree gives them in the order of the file.
    from: usize,
}

impl<'a> FnFinder<'a> {
    fn new(source: &'a str) -> Self {
        Self { source, from: 0 }
    }

    /// The text from `fn name` on, and the number of lines before it.
    fn next_fn(&mut self, name: &str) -> (&'a str, usize) {
        let head = format!("fn {name}");
        let ends_word = |rest: &str| rest.starts_with(['(', '<', ' ', '\n']);
        if let Some((at, _)) = self.source[self.from..]
            .match_indices(&head)
            .find(|(at, _)| ends_word(&self.source[self.from + at + head.len()..]))
        {
            self.from += at + head.len();
        }
        let start = self.from.saturating_sub(head.len());
        let start = if self.source[..self.from].ends_with(&head) {
            start
        } else {
            0
        };
        (
            &self.source[start..],
            self.source[..start].matches('\n').count(),
        )
    }
}

/// The label of a collection without a name, such as `a.union(b)`.
const UNNAMED: &str = "collection";

#[derive(Default, Clone)]
struct DivState {
    /// Local variable -> optional source collection name (from `let n = items.len();`).
    len_aliases: HashMap<String, Option<String>>,
    /// Identifiers / collection names proven non-zero in the current lexical scope.
    guarded: HashSet<String>,
}

fn check_block(
    block: &Block,
    state: &mut DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    let mut scoped = state.clone();
    for stmt in &block.stmts {
        check_stmt(stmt, &mut scoped, file, source, out);
    }
}

fn check_stmt(
    stmt: &Stmt,
    state: &mut DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match stmt {
        Stmt::Local(local) => handle_local_binding(local, state, file, source, out),
        Stmt::Expr(expr, _) => handle_expr_stmt(expr, state, file, source, out),
        _ => {}
    }
}

fn handle_local_binding(
    local: &syn::Local,
    state: &mut DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    let Some(init) = &local.init else {
        return;
    };
    check_expr(&init.expr, state, file, source, out);
    let Some(var) = pat_ident(&local.pat) else {
        return;
    };
    if is_max_one_guard(&init.expr) {
        state.guarded.insert(var);
    } else if let Some(coll) = extract_len_or_count_source(&init.expr) {
        state.len_aliases.insert(var, coll);
    } else {
        state.len_aliases.remove(&var);
    }
}

fn handle_expr_stmt(
    expr: &Expr,
    state: &mut DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    check_expr(expr, state, file, source, out);
    if let Expr::If(eif) = expr {
        if block_diverges(&eif.then_branch) && eif.else_branch.is_none() {
            let mut zeros = Vec::new();
            collect_zero_checked_idents(&eif.cond, &mut zeros);
            state.guarded.extend(zeros);
        }
    }
}

fn check_expr(
    expr: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match expr {
        Expr::Binary(eb) => check_binary_expr(eb, state, file, source, out),
        Expr::If(eif) => check_if_expr(eif, state, file, source, out),
        Expr::Block(_) | Expr::ForLoop(_) | Expr::While(_) | Expr::Loop(_) | Expr::Match(_) => {
            check_control_expr(expr, state, file, source, out);
        }
        _ => check_compound_expr(expr, state, file, source, out),
    }
}

fn check_binary_expr(
    eb: &ExprBinary,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    check_expr(&eb.left, state, file, source, out);
    match eb.op {
        BinOp::And(_) => {
            let mut rhs_state = state.clone();
            let mut nonzero = Vec::new();
            collect_nonzero_checked_idents(&eb.left, &mut nonzero);
            rhs_state.guarded.extend(nonzero);
            check_expr(&eb.right, &rhs_state, file, source, out);
        }
        BinOp::Or(_) => {
            let mut rhs_state = state.clone();
            let mut zeros = Vec::new();
            collect_zero_checked_idents(&eb.left, &mut zeros);
            rhs_state.guarded.extend(zeros);
            check_expr(&eb.right, &rhs_state, file, source, out);
        }
        _ => {
            check_expr(&eb.right, state, file, source, out);
            if matches!(eb.op, BinOp::Div(_) | BinOp::DivAssign(_)) {
                check_div_rhs(&eb.right, state, file, source, out);
            }
        }
    }
}

fn check_control_expr(
    expr: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match expr {
        Expr::Block(b) => check_scoped_div_block(&b.block, state, file, source, out),
        Expr::ForLoop(ef) => check_for_expr(ef, state, file, source, out),
        Expr::While(_) | Expr::Loop(_) => check_loop_expr(expr, state, file, source, out),
        Expr::Match(em) => check_match_expr(em, state, file, source, out),
        _ => {}
    }
}

fn check_loop_expr(
    expr: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match expr {
        Expr::While(ew) => {
            check_expr(&ew.cond, state, file, source, out);
            check_scoped_div_block(&ew.body, state, file, source, out);
        }
        Expr::Loop(el) => check_scoped_div_block(&el.body, state, file, source, out),
        _ => {}
    }
}

fn check_scoped_div_block(
    block: &Block,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    let mut inner = state.clone();
    check_block(block, &mut inner, file, source, out);
}

fn check_for_expr(
    ef: &syn::ExprForLoop,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    check_expr(&ef.expr, state, file, source, out);
    let mut inner = state.clone();
    if let Some(coll) = extract_iterated_collection(&ef.expr) {
        inner.guarded.insert(coll);
    }
    check_block(&ef.body, &mut inner, file, source, out);
}

fn check_match_expr(
    em: &syn::ExprMatch,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    check_expr(&em.expr, state, file, source, out);
    for arm in &em.arms {
        check_expr(&arm.body, state, file, source, out);
    }
}

fn check_compound_expr(
    expr: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match expr {
        Expr::Call(_) | Expr::MethodCall(_) | Expr::Tuple(_) | Expr::Struct(_) => {
            check_call_or_aggregate_expr(expr, state, file, source, out);
        }
        _ => check_wrapper_expr(expr, state, file, source, out),
    }
}

fn check_call_or_aggregate_expr(
    expr: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match expr {
        Expr::Call(ec) => check_expr_iter(ec.args.iter(), state, file, source, out),
        Expr::MethodCall(mc) => {
            check_expr(&mc.receiver, state, file, source, out);
            check_expr_iter(mc.args.iter(), state, file, source, out);
        }
        Expr::Tuple(t) => check_expr_iter(t.elems.iter(), state, file, source, out),
        Expr::Struct(s) => {
            check_expr_iter(s.fields.iter().map(|f| &f.expr), state, file, source, out)
        }
        _ => {}
    }
}

fn check_wrapper_expr(
    expr: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match expr {
        Expr::Paren(p) => check_expr(&p.expr, state, file, source, out),
        Expr::Cast(c) => check_expr(&c.expr, state, file, source, out),
        Expr::Let(l) => check_expr(&l.expr, state, file, source, out),
        _ => check_assign_or_return_expr(expr, state, file, source, out),
    }
}

fn check_assign_or_return_expr(
    expr: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    match expr {
        Expr::Assign(a) => {
            check_expr(&a.left, state, file, source, out);
            check_expr(&a.right, state, file, source, out);
        }
        Expr::Return(r) => {
            if let Some(e) = &r.expr {
                check_expr(e, state, file, source, out);
            }
        }
        _ => {}
    }
}

fn check_expr_iter<'a>(
    iter: impl Iterator<Item = &'a Expr>,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    for e in iter {
        check_expr(e, state, file, source, out);
    }
}

fn check_if_expr(
    eif: &ExprIf,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    check_expr(&eif.cond, state, file, source, out);
    let mut then_state = state.clone();
    let mut nonzero = Vec::new();
    collect_nonzero_checked_idents(&eif.cond, &mut nonzero);
    for id in nonzero {
        then_state.guarded.insert(id);
    }
    check_block(&eif.then_branch, &mut then_state, file, source, out);
    if let Some((_, else_expr)) = &eif.else_branch {
        let mut else_state = state.clone();
        let mut zeros = Vec::new();
        collect_zero_checked_idents(&eif.cond, &mut zeros);
        for z in zeros {
            else_state.guarded.insert(z);
        }
        check_expr(else_expr, &else_state, file, source, out);
    }
}

fn check_div_rhs(
    rhs: &Expr,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    let inner = unwrap_float_cast(rhs);
    if is_max_one_guard(rhs) || is_max_one_guard(inner) {
        return;
    }
    if let Some(coll_opt) = extract_len_or_count_source(inner) {
        check_direct_len_div(&coll_opt, state, file, source, out);
    } else if let Some(var) = extract_ident(inner) {
        check_alias_len_div(&var, state, file, source, out);
    }
}

fn check_direct_len_div(
    coll_opt: &Option<String>,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    let guard = if coll_opt
        .as_deref()
        .is_some_and(|c| state.guarded.contains(c))
    {
        DivGuard::PositiveCheck
    } else {
        DivGuard::None
    };
    if !is_denom_guarded(guard) {
        let label = coll_opt.as_deref().unwrap_or(UNNAMED);
        out.push(CbPatternViolation {
            pattern_id: "CB-1228".to_string(),
            file: file.to_string(),
            line: find_div_line(source, label, true, out),
            description: format!(
                "Unguarded division by `{label}.len()`/`.count()` (produces NaN/Inf or panics when empty)"
            ),
            severity: Severity::Warning,
        });
    }
}

fn check_alias_len_div(
    var: &str,
    state: &DivState,
    file: &str,
    source: &str,
    out: &mut Vec<CbPatternViolation>,
) {
    let Some(coll_opt) = state.len_aliases.get(var) else {
        return;
    };
    let is_guarded = state.guarded.contains(var)
        || coll_opt
            .as_deref()
            .is_some_and(|c| state.guarded.contains(c));
    let guard = if is_guarded {
        DivGuard::PositiveCheck
    } else {
        DivGuard::None
    };
    if !is_denom_guarded(guard) {
        out.push(CbPatternViolation {
            pattern_id: "CB-1228".to_string(),
            file: file.to_string(),
            line: find_div_line(source, var, false, out),
            description: format!(
                "Unguarded division by `.len()`/`.count()` alias `{var}` without zero-guard"
            ),
            severity: Severity::Warning,
        });
    }
}

fn unwrap_float_cast(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(p) => unwrap_float_cast(&p.expr),
        Expr::Cast(ExprCast { expr: inner, .. }) => unwrap_float_cast(inner),
        Expr::Call(ec) => unwrap_float_from_arg(ec).map_or(expr, unwrap_float_cast),
        _ => expr,
    }
}

fn unwrap_float_from_arg(ec: &syn::ExprCall) -> Option<&Expr> {
    (ec.args.len() == 1 && is_float_from_call(&ec.func))
        .then(|| ec.args.first())
        .flatten()
}

fn is_float_from_call(func: &Expr) -> bool {
    let Expr::Path(p) = func else {
        return false;
    };
    let segs: Vec<String> = p
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    matches!(
        segs.as_slice(),
        [a, b] if (a == "f64" || a == "f32") && b == "from"
    )
}

fn extract_len_or_count_source(expr: &Expr) -> Option<Option<String>> {
    let inner = unwrap_float_cast(expr);
    let Expr::MethodCall(ExprMethodCall {
        receiver,
        method,
        args,
        ..
    }) = inner
    else {
        return None;
    };
    if !args.is_empty() || (method != "len" && method != "count") {
        return None;
    }
    Some(extract_ident(receiver))
}

fn extract_iterated_collection(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Reference(r) => extract_ident(&r.expr),
        Expr::MethodCall(mc) if matches!(mc.method.to_string().as_str(), "iter" | "iter_mut") => {
            extract_ident(&mc.receiver)
        }
        _ => extract_ident(expr),
    }
}

fn extract_ident(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Path(p) => p.path.get_ident().map(ToString::to_string),
        Expr::Field(ef) => extract_named_member(&ef.member),
        Expr::Reference(r) => extract_ident(&r.expr),
        Expr::Paren(p) => extract_ident(&p.expr),
        _ => None,
    }
}

fn extract_named_member(member: &syn::Member) -> Option<String> {
    match member {
        syn::Member::Named(id) => Some(id.to_string()),
        syn::Member::Unnamed(_) => None,
    }
}

fn pat_ident(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Ident(id) => Some(id.ident.to_string()),
        Pat::Type(pt) => pat_ident(&pt.pat),
        _ => None,
    }
}

fn collect_nonzero_checked_idents(cond: &Expr, out: &mut Vec<String>) {
    match cond {
        Expr::Paren(p) => collect_nonzero_checked_idents(&p.expr, out),
        Expr::Unary(u) if matches!(u.op, UnOp::Not(_)) => collect_negated_is_empty(&u.expr, out),
        Expr::Binary(eb) => collect_nonzero_binary(eb, out),
        _ => {}
    }
}

fn collect_negated_is_empty(inner: &Expr, out: &mut Vec<String>) {
    if let Expr::MethodCall(mc) = inner {
        if mc.method == "is_empty" && mc.args.is_empty() {
            if let Some(id) = extract_ident(&mc.receiver) {
                out.push(id);
            }
        }
    }
}

fn is_nonneg_lit(expr: &Expr) -> bool {
    is_zero_lit(expr) || is_positive_numeric_lit(expr)
}

fn is_lhs_positive_cmp(eb: &ExprBinary) -> bool {
    (matches!(eb.op, BinOp::Gt(_)) && is_nonneg_lit(&eb.right))
        || (matches!(eb.op, BinOp::Ge(_)) && is_positive_numeric_lit(&eb.right))
        || (matches!(eb.op, BinOp::Ne(_)) && is_zero_lit(&eb.right))
}

fn is_rhs_positive_cmp(eb: &ExprBinary) -> bool {
    (matches!(eb.op, BinOp::Lt(_)) && is_nonneg_lit(&eb.left))
        || (matches!(eb.op, BinOp::Ne(_)) && is_zero_lit(&eb.left))
}

fn collect_nonzero_binary(eb: &ExprBinary, out: &mut Vec<String>) {
    if matches!(eb.op, BinOp::And(_)) {
        collect_nonzero_checked_idents(&eb.left, out);
        collect_nonzero_checked_idents(&eb.right, out);
    } else if is_lhs_positive_cmp(eb) {
        push_guarded_target(&eb.left, out);
    } else if is_rhs_positive_cmp(eb) {
        push_guarded_target(&eb.right, out);
    }
}

fn collect_zero_checked_idents(cond: &Expr, out: &mut Vec<String>) {
    match cond {
        Expr::Paren(p) => collect_zero_checked_idents(&p.expr, out),
        Expr::MethodCall(mc) => collect_zero_method(mc, out),
        Expr::Binary(eb) => collect_zero_binary(eb, out),
        _ => {}
    }
}

fn collect_zero_method(mc: &ExprMethodCall, out: &mut Vec<String>) {
    if mc.method == "is_empty" && mc.args.is_empty() {
        if let Some(id) = extract_ident(&mc.receiver) {
            out.push(id);
        }
    } else if mc.method == "all" && mc.args.len() == 1 {
        // `[].iter().all(...)` is vacuously true, so returning when `.all(...)`
        // holds guarantees the underlying collection is non-empty afterward.
        if let Some(id) = extract_iterated_collection(&mc.receiver) {
            out.push(id);
        }
    }
}

fn is_lhs_zero_cmp(eb: &ExprBinary) -> bool {
    (matches!(eb.op, BinOp::Eq(_)) && is_zero_lit(&eb.right))
        || (matches!(eb.op, BinOp::Lt(_)) && is_positive_numeric_lit(&eb.right))
        || (matches!(eb.op, BinOp::Le(_)) && is_nonneg_lit(&eb.right))
}

fn collect_zero_binary(eb: &ExprBinary, out: &mut Vec<String>) {
    if matches!(eb.op, BinOp::Or(_)) {
        // When `a || b` is false, both are false.
        collect_zero_checked_idents(&eb.left, out);
        collect_zero_checked_idents(&eb.right, out);
    } else if is_lhs_zero_cmp(eb) {
        push_guarded_target(&eb.left, out);
    } else if matches!(eb.op, BinOp::Eq(_)) && is_zero_lit(&eb.left) {
        push_guarded_target(&eb.right, out);
    }
}

fn push_guarded_target(expr: &Expr, out: &mut Vec<String>) {
    if let Some(Some(coll)) = extract_len_or_count_source(expr) {
        out.push(coll);
    } else if let Some(id) = extract_ident(expr) {
        out.push(id);
    }
}

fn block_diverges(block: &Block) -> bool {
    match block.stmts.last() {
        Some(Stmt::Expr(Expr::Return(_) | Expr::Break(_) | Expr::Continue(_), _)) => true,
        Some(Stmt::Expr(Expr::Macro(ExprMacro { mac, .. }), _)) => macro_diverges(mac),
        // `bail!(...);`, with the semicolon
        Some(Stmt::Macro(stmt)) => macro_diverges(&stmt.mac),
        _ => false,
    }
}

fn macro_diverges(mac: &syn::Macro) -> bool {
    mac.path.segments.last().is_some_and(|s| {
        matches!(
            s.ident.to_string().as_str(),
            "bail" | "panic" | "unreachable"
        )
    })
}

fn is_zero_lit(expr: &Expr) -> bool {
    let Expr::Lit(l) = expr else {
        return false;
    };
    match &l.lit {
        syn::Lit::Int(i) => i.base10_parse::<u64>().ok() == Some(0),
        syn::Lit::Float(f) => f.base10_parse::<f64>().ok() == Some(0.0),
        _ => false,
    }
}

fn is_positive_numeric_lit(expr: &Expr) -> bool {
    let Expr::Lit(l) = expr else {
        return false;
    };
    match &l.lit {
        syn::Lit::Int(i) => i.base10_parse::<u64>().ok().is_some_and(|v| v >= 1),
        syn::Lit::Float(f) => f.base10_parse::<f64>().ok().is_some_and(|v| v > 0.0),
        _ => false,
    }
}

/// The line of the next division by `label` in `source`, after the last one in `found`.
fn find_div_line(
    source: &str,
    label: &str,
    is_len_call: bool,
    found: &[CbPatternViolation],
) -> usize {
    let quoted = [format!("`{label}`"), format!("`{label}.len()`")];
    let last = found
        .iter()
        .filter(|v| quoted.iter().any(|q| v.description.contains(q)))
        .map(|v| v.line)
        .max();
    let names = |line: &str| {
        if !is_len_call {
            starts_with_word(line, label)
        } else if label == UNNAMED {
            line.contains(".len()") || line.contains(".count()")
        } else {
            line.contains(&format!("{label}.len()")) || line.contains(&format!("{label}.count()"))
        }
    };
    let divides = |line: &str| {
        let code = line.split("//").next().unwrap_or_default();
        code.split('/').skip(1).any(names)
    };
    source
        .lines()
        .enumerate()
        .skip(last.unwrap_or(0))
        .find(|(_, line)| divides(line))
        .map(|(i, _)| i + 1)
        .or(last)
        .unwrap_or(1)
}

/// Whether a denominator, such as ` n as f64`, `(n)` or `= f64::from(n)`, is `word`.
fn starts_with_word(denominator: &str, word: &str) -> bool {
    let code = denominator
        .replace("f64::from", "")
        .replace("f32::from", "");
    code.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '_')
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()
        == Some(word)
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
    fn cb1228_planted_wave1_divzero_red_green() {
        // Exact Wave 1 bugs: inline .len() as f64 (onboarding_scoring) + local alias (impl_spec)
        let buggy = r#"
            fn phase_progress(phase_tutorials: &[String], completed: usize) -> f64 {
                (completed as f64 / phase_tutorials.len() as f64) * 100.0
            }
            fn task_status(all_items: &[i32], checked: usize) -> f64 {
                let total = all_items.len();
                (checked as f64 / total as f64) * 100.0
            }
        "#;
        let red = detect_cb1228_in_source("src/demo.rs", buggy);
        assert_eq!(
            red.len(),
            2,
            "both Wave 1 div-by-zero bugs must fire: {red:?}"
        );

        let fixed = r#"
            fn phase_progress(phase_tutorials: &[String], completed: usize) -> f64 {
                if phase_tutorials.is_empty() {
                    return 0.0;
                }
                (completed as f64 / phase_tutorials.len() as f64) * 100.0
            }
            fn task_status(all_items: &[i32], checked: usize) -> f64 {
                let total = all_items.len();
                if total > 0 {
                    (checked as f64 / total as f64) * 100.0
                } else {
                    0.0
                }
            }
        "#;
        assert!(
            detect_cb1228_in_source("src/demo.rs", fixed).is_empty(),
            "guarded Wave 1 forms must pass"
        );
    }

    #[test]
    fn cb1228_names_the_line_of_each_division() {
        let source = "\
/// `total / xs.len()` in a comment is no division.
fn guarded(xs: &[f64]) -> f64 {
    if xs.is_empty() { return 0.0; }
    1.0 / xs.len() as f64
}
fn two(xs: &[f64]) -> (f64, f64) {
    // 1.0 / xs.len()
    let a = 1.0 / xs.len() as f64;
    let b = 2.0
        / xs.len() as f64;
    (a, b)
}
fn unnamed(a: &S, b: &S) -> f64 {
    1.0 / a.union(b).count() as f64
}
fn alias(xs: &[f64]) -> f64 {
    let n = xs.len();
    let middle = xs[n / 2];
    middle / n as f64
}
";
        let lines: Vec<usize> = detect_cb1228_in_source("src/demo.rs", source)
            .iter()
            .map(|v| v.line)
            .collect();
        assert_eq!(lines, [8, 10, 14, 19]);
    }

    #[test]
    fn cb1228_knows_bail_with_a_semicolon_and_an_or_of_checks() {
        let safe = r#"
            fn bails(xs: &[f64]) -> anyhow::Result<f64> {
                if xs.is_empty() { anyhow::bail!("empty"); }
                Ok(1.0 / xs.len() as f64)
            }
            fn either(xs: &[f64], ys: &[f64]) -> f64 {
                if xs.is_empty() || ys.len() == 0 { return 0.0; }
                1.0 / xs.len() as f64 + 1.0 / ys.len() as f64
            }
        "#;
        assert_eq!(detect_cb1228_in_source("src/demo.rs", safe).len(), 0);
        // `println!` does not leave the function.
        let unsafe_ = safe.replace("anyhow::bail!", "println!");
        assert_eq!(detect_cb1228_in_source("src/demo.rs", &unsafe_).len(), 1);
    }

    #[test]
    fn cb1228_fable52_false_positive_controls() {
        let safe = r#"
            fn loop_invariant(items: &[f64]) -> f64 {
                let mut acc = 0.0;
                for x in items {
                    acc += x / items.len() as f64;
                }
                acc
            }
            fn clamped_binding(items: &[f64]) -> f64 {
                let n = items.len().max(1);
                10.0 / n as f64
            }
            fn literal_denom(x: f64) -> f64 {
                let n = 10;
                x / n as f64
            }
            fn early_return_collection_link(items: &[f64]) -> f64 {
                let total = items.len();
                if items.is_empty() {
                    return 0.0;
                }
                1.0 / total as f64
            }
        "#;
        assert!(
            detect_cb1228_in_source("src/safe.rs", safe).is_empty(),
            "fable52 FP controls must produce 0 findings"
        );
    }

    #[test]
    fn cb1228_short_circuit_and_threshold_guards() {
        let safe = r#"
            fn short_circuit_and_or(items: &[f64]) -> bool {
                let n = items.len();
                let a = n > 0 && (1.0 / n as f64) > 0.5;
                let b = items.is_empty() || (1.0 / items.len() as f64) > 0.5;
                a && b
            }
            fn threshold_and_vacuous_all(items: &[f64]) -> f64 {
                if items.len() < 2 {
                    return 0.0;
                }
                if items.iter().all(|x| *x == 0.0) {
                    return 0.0;
                }
                if items.len() > 3 {
                    return 1.0 / items.len() as f64;
                }
                2.0 / items.len() as f64
            }
        "#;
        assert!(
            detect_cb1228_in_source("src/safe2.rs", safe).is_empty(),
            "short-circuit and threshold guards must produce 0 findings"
        );
    }

    #[test]
    fn cb1228_decision_kernel_guard_lattice() {
        assert!(!is_denom_guarded(DivGuard::None));
        assert!(is_denom_guarded(DivGuard::MaxOne));
        assert!(is_denom_guarded(DivGuard::PositiveCheck));
        assert!(is_denom_guarded(DivGuard::NonZeroCheck));
        assert!(is_denom_guarded(DivGuard::EarlyReturnZero));
        assert!(is_denom_guarded(DivGuard::LoopInvariant));
    }
}
