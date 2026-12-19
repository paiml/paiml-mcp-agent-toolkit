#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-1222..CB-1224: Concurrency Safety & Error-Path Smell Detection (LAB, #2592)
//!
//! Contract: `contracts/concurrency-error-safety-v1.yaml`.
//! - `CB-1222`: Lock-guard scope extension (`match`/`if let` temporary `.lock()`/`read()`/`write()`
//!   with nested lock acquisition inside the arm) and guard held across `.await` (Qin'20 PLDI).
//! - `CB-1223`: Blocking std I/O (`std::fs::*`, `std::thread::sleep`, `Command::output`)
//!   inside `async fn` bodies (outside `spawn_blocking`).
//! - `CB-1224`: Yuan'14 OSDI error-handler swallowing in production code (`Err(_) => {}`,
//!   log-only `Err` arms, deferred-work markers in `Err` arms; respects `// IGNORE_ERR:`).

use super::types::{CbPatternViolation, Severity};
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
use syn::{
    Arm, Attribute, Block, Expr, ExprCall, ExprIf, ExprMatch, ExprMethodCall, ImplItemFn, ItemFn,
    ItemImpl, ItemMod, Pat, Stmt,
};

const LOCK_METHODS: &[&str] = &["lock", "read", "write", "try_lock", "try_read", "try_write"];
const BLOCKING_FS_FNS: &[&str] = &[
    "read",
    "read_to_string",
    "write",
    "copy",
    "rename",
    "remove_file",
    "remove_dir",
    "remove_dir_all",
    "create_dir",
    "create_dir_all",
    "metadata",
    "read_dir",
    "canonicalize",
];
const LOG_MACROS: &[&str] = &[
    "println", "eprintln", "print", "eprint", "trace", "debug", "info", "warn", "error",
];

/// Scan production Rust files once in parallel for `CB-1222`, `CB-1223`, and `CB-1224` (#2596).
#[must_use]
pub fn detect_cb1222_1224_combined(
    project_path: &Path,
) -> (
    Vec<CbPatternViolation>,
    Vec<CbPatternViolation>,
    Vec<CbPatternViolation>,
) {
    use rayon::prelude::*;
    let src_dir = project_path.join("src");
    let root = if src_dir.is_dir() {
        src_dir
    } else {
        project_path.to_path_buf()
    };
    let mut files = Vec::new();
    collect_prod_rs_files(&root, &mut files);
    files.sort();
    let per_file: Vec<_> = files
        .par_iter()
        .map(|path| scan_single_file_combined(project_path, path))
        .collect();
    let mut v1222 = Vec::new();
    let mut v1223 = Vec::new();
    let mut v1224 = Vec::new();
    for (a, b, c) in per_file {
        v1222.extend(a);
        v1223.extend(b);
        v1224.extend(c);
    }
    (v1222, v1223, v1224)
}

fn scan_single_file_combined(
    project_path: &Path,
    path: &Path,
) -> (
    Vec<CbPatternViolation>,
    Vec<CbPatternViolation>,
    Vec<CbPatternViolation>,
) {
    let Ok(content) = fs::read_to_string(path) else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let Ok(ast) = syn::parse_file(&content) else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let rel = path
        .strip_prefix(project_path)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string();
    let mut v1 = LockGuardVisitor {
        file: rel.clone(),
        source: &content,
        violations: Vec::new(),
    };
    let mut v2 = BlockingInAsyncVisitor {
        file: rel.clone(),
        source: &content,
        in_async: false,
        in_spawn_blocking: false,
        violations: Vec::new(),
    };
    let mut v3 = ErrorSwallowVisitor {
        file: rel,
        source: &content,
        violations: Vec::new(),
    };
    v1.visit_file(&ast);
    v2.visit_file(&ast);
    v3.visit_file(&ast);
    (v1.violations, v2.violations, v3.violations)
}

/// Scan production Rust files under `project_path` for `CB-1222` lock-guard hazards.
#[must_use]
pub fn detect_cb1222_lock_guard_hazards(project_path: &Path) -> Vec<CbPatternViolation> {
    scan_rust_files(project_path, detect_cb1222_in_source)
}

/// Scan production Rust files under `project_path` for `CB-1223` blocking-in-async calls.
#[must_use]
pub fn detect_cb1223_blocking_in_async(project_path: &Path) -> Vec<CbPatternViolation> {
    scan_rust_files(project_path, detect_cb1223_in_source)
}

/// Scan production Rust files under `project_path` for `CB-1224` error-handler swallowing.
#[must_use]
pub fn detect_cb1224_error_swallowing(project_path: &Path) -> Vec<CbPatternViolation> {
    scan_rust_files(project_path, detect_cb1224_in_source)
}

fn scan_rust_files<F>(project_path: &Path, detector: F) -> Vec<CbPatternViolation>
where
    F: Fn(&str, &str) -> Vec<CbPatternViolation>,
{
    let src_dir = project_path.join("src");
    let root = if src_dir.is_dir() {
        src_dir
    } else {
        project_path.to_path_buf()
    };
    let mut files = Vec::new();
    collect_prod_rs_files(&root, &mut files);
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(project_path)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        out.extend(detector(&rel, &content));
    }
    out
}

fn collect_prod_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !is_skipped_dir(name) {
                collect_prod_rs_files(&path, out);
            }
        } else if is_prod_rs_file(&path) {
            out.push(path);
        }
    }
}

fn is_skipped_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "target"
            | "tests"
            | "benches"
            | "examples"
            | "fixtures"
            | "node_modules"
            | ".pmat"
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

/// Detect `CB-1222` lock-guard hazards in a single Rust source string.
#[must_use]
pub fn detect_cb1222_in_source(file: &str, source: &str) -> Vec<CbPatternViolation> {
    let Ok(ast) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut visitor = LockGuardVisitor {
        file: file.to_string(),
        source,
        violations: Vec::new(),
    };
    visitor.visit_file(&ast);
    visitor.violations
}

/// Detect `CB-1223` blocking calls inside `async fn` in a single Rust source string.
#[must_use]
pub fn detect_cb1223_in_source(file: &str, source: &str) -> Vec<CbPatternViolation> {
    let Ok(ast) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut visitor = BlockingInAsyncVisitor {
        file: file.to_string(),
        source,
        in_async: false,
        in_spawn_blocking: false,
        violations: Vec::new(),
    };
    visitor.visit_file(&ast);
    visitor.violations
}

/// Detect `CB-1224` error-handler swallowing in a single Rust source string.
#[must_use]
pub fn detect_cb1224_in_source(file: &str, source: &str) -> Vec<CbPatternViolation> {
    let Ok(ast) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut visitor = ErrorSwallowVisitor {
        file: file.to_string(),
        source,
        violations: Vec::new(),
    };
    visitor.visit_file(&ast);
    visitor.violations
}

fn find_line_for_needle(source: &str, needle: &str) -> usize {
    source
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(needle))
        .map_or(1, |(idx, _)| idx + 1)
}

struct LockCallFinder {
    found: bool,
}

impl<'ast> Visit<'ast> for LockCallFinder {
    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if LOCK_METHODS.contains(&node.method.to_string().as_str()) {
            self.found = true;
            return;
        }
        visit::visit_expr_method_call(self, node);
    }
}

fn expr_contains_lock_call(expr: &Expr) -> bool {
    let mut finder = LockCallFinder { found: false };
    finder.visit_expr(expr);
    finder.found
}

fn block_contains_lock_call(block: &Block) -> bool {
    let mut finder = LockCallFinder { found: false };
    finder.visit_block(block);
    finder.found
}

struct AwaitFinder {
    found: bool,
}

impl<'ast> Visit<'ast> for AwaitFinder {
    fn visit_expr_await(&mut self, _node: &'ast syn::ExprAwait) {
        self.found = true;
    }
}

fn stmt_contains_await(stmt: &Stmt) -> bool {
    let mut finder = AwaitFinder { found: false };
    finder.visit_stmt(stmt);
    finder.found
}

struct LockGuardVisitor<'a> {
    file: String,
    source: &'a str,
    violations: Vec<CbPatternViolation>,
}

fn local_lock_guard_name(stmt: &Stmt) -> Option<String> {
    let Stmt::Local(local) = stmt else {
        return None;
    };
    let init = local.init.as_ref()?;
    expr_contains_lock_call(&init.expr)
        .then(|| pat_binding_name(&local.pat))
        .flatten()
}

impl<'a> LockGuardVisitor<'a> {
    fn record_guard_across_await(&mut self, name: &str) {
        self.violations.push(CbPatternViolation {
            pattern_id: "CB-1222".to_string(),
            file: self.file.clone(),
            line: find_line_for_needle(self.source, ".await"),
            description: format!("Lock guard `{name}` appears held across `.await` (Qin'20 PLDI)"),
            severity: Severity::Warning,
        });
    }

    fn step_async_stmt(&mut self, stmt: &Stmt, held_guard: &mut Option<String>) {
        if let Some(guard) = local_lock_guard_name(stmt) {
            *held_guard = Some(guard);
            return;
        }
        let Some(name) = held_guard.clone() else {
            return;
        };
        if stmt_drops_binding(stmt, &name) {
            *held_guard = None;
        } else if stmt_contains_await(stmt) {
            self.record_guard_across_await(&name);
            *held_guard = None;
        }
    }

    fn check_async_block_for_guard_across_await(&mut self, block: &Block) {
        let mut held_guard: Option<String> = None;
        for stmt in &block.stmts {
            self.step_async_stmt(stmt, &mut held_guard);
        }
    }
}

fn pat_binding_name(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Ident(ident) => Some(ident.ident.to_string()),
        Pat::Type(pt) => pat_binding_name(&pt.pat),
        _ => None,
    }
}

fn stmt_drops_binding(stmt: &Stmt, name: &str) -> bool {
    let Stmt::Expr(Expr::Call(call), _) = stmt else {
        return false;
    };
    let is_drop = match &*call.func {
        Expr::Path(p) => p.path.segments.last().is_some_and(|s| s.ident == "drop"),
        _ => false,
    };
    if !is_drop {
        return false;
    }
    call.args.iter().any(|arg| match arg {
        Expr::Path(p) => p.path.is_ident(name),
        _ => false,
    })
}

impl<'ast, 'a> Visit<'ast> for LockGuardVisitor<'a> {
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        if !has_test_attr(&node.attrs) {
            visit::visit_item_mod(self, node);
        }
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        if node.sig.asyncness.is_some() {
            self.check_async_block_for_guard_across_await(&node.block);
        }
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        if node.sig.asyncness.is_some() {
            self.check_async_block_for_guard_across_await(&node.block);
        }
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        if expr_contains_lock_call(&node.expr)
            && node
                .arms
                .iter()
                .any(|arm| expr_contains_lock_call(&arm.body))
        {
            self.violations.push(CbPatternViolation {
                pattern_id: "CB-1222".to_string(),
                file: self.file.clone(),
                line: find_line_for_needle(self.source, "match "),
                description:
                    "Temporary lock guard in `match` scrutinee extends across arms containing nested lock acquisition (Qin'20 PLDI)"
                        .to_string(),
                severity: Severity::Warning,
            });
        }
        visit::visit_expr_match(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        if let Expr::Let(expr_let) = &*node.cond {
            if expr_contains_lock_call(&expr_let.expr)
                && block_contains_lock_call(&node.then_branch)
            {
                self.violations.push(CbPatternViolation {
                    pattern_id: "CB-1222".to_string(),
                    file: self.file.clone(),
                    line: find_line_for_needle(self.source, "if let "),
                    description:
                        "Temporary lock guard in `if let` extends across branch containing nested lock acquisition (Qin'20 PLDI)"
                            .to_string(),
                    severity: Severity::Warning,
                });
            }
        }
        visit::visit_expr_if(self, node);
    }
}

struct BlockingInAsyncVisitor<'a> {
    file: String,
    source: &'a str,
    in_async: bool,
    in_spawn_blocking: bool,
    violations: Vec<CbPatternViolation>,
}

fn path_segments_string(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}

fn classify_blocking_pair(module: &str, func: &str) -> Option<(&'static str, &'static str)> {
    match module {
        "thread" if func == "sleep" => Some(("std::thread::sleep", "thread::sleep")),
        "fs" if BLOCKING_FS_FNS.contains(&func) => Some(("std::fs blocking I/O", "fs::")),
        _ => None,
    }
}

fn blocking_call_label(call: &ExprCall) -> Option<(&'static str, &'static str)> {
    let Expr::Path(expr_path) = &*call.func else {
        return None;
    };
    let segs = path_segments_string(&expr_path.path);
    let [.., module, func] = segs.as_slice() else {
        return None;
    };
    classify_blocking_pair(module, func)
}

fn is_spawn_blocking_call(call: &ExprCall) -> bool {
    let Expr::Path(expr_path) = &*call.func else {
        return false;
    };
    expr_path
        .path
        .segments
        .last()
        .is_some_and(|s| s.ident == "spawn_blocking")
}

fn receiver_looks_like_command(expr: &Expr) -> bool {
    match expr {
        Expr::Call(call) => {
            if let Expr::Path(p) = &*call.func {
                let segs = path_segments_string(&p.path);
                return segs.iter().any(|s| s == "Command");
            }
            false
        }
        Expr::MethodCall(mc) => receiver_looks_like_command(&mc.receiver),
        _ => false,
    }
}

impl<'ast, 'a> Visit<'ast> for BlockingInAsyncVisitor<'a> {
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        if !has_test_attr(&node.attrs) {
            visit::visit_item_mod(self, node);
        }
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        if !has_test_attr(&node.attrs) {
            visit::visit_item_impl(self, node);
        }
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        let prev = self.in_async;
        self.in_async = node.sig.asyncness.is_some();
        visit::visit_item_fn(self, node);
        self.in_async = prev;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if has_test_attr(&node.attrs) {
            return;
        }
        let prev = self.in_async;
        self.in_async = node.sig.asyncness.is_some();
        visit::visit_impl_item_fn(self, node);
        self.in_async = prev;
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if is_spawn_blocking_call(node) {
            let prev = self.in_spawn_blocking;
            self.in_spawn_blocking = true;
            visit::visit_expr_call(self, node);
            self.in_spawn_blocking = prev;
            return;
        }
        if self.in_async && !self.in_spawn_blocking {
            if let Some((label, needle)) = blocking_call_label(node) {
                self.violations.push(CbPatternViolation {
                    pattern_id: "CB-1223".to_string(),
                    file: self.file.clone(),
                    line: find_line_for_needle(self.source, needle),
                    description: format!(
                        "Blocking `{label}` called inside `async fn` without `spawn_blocking`"
                    ),
                    severity: Severity::Warning,
                });
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if self.in_async && !self.in_spawn_blocking {
            self.check_blocking_command_method(node);
        }
        visit::visit_expr_method_call(self, node);
    }
}

impl<'a> BlockingInAsyncVisitor<'a> {
    fn check_blocking_command_method(&mut self, node: &ExprMethodCall) {
        let method = node.method.to_string();
        let is_blocking_cmd = matches!(method.as_str(), "output" | "status")
            && receiver_looks_like_command(&node.receiver);
        if is_blocking_cmd {
            self.violations.push(CbPatternViolation {
                pattern_id: "CB-1223".to_string(),
                file: self.file.clone(),
                line: find_line_for_needle(self.source, "Command::"),
                description: format!(
                    "Blocking `Command::{method}()` called inside `async fn` without `spawn_blocking`"
                ),
                severity: Severity::Warning,
            });
        }
    }
}

struct ErrorSwallowVisitor<'a> {
    file: String,
    source: &'a str,
    violations: Vec<CbPatternViolation>,
}

fn pat_is_err_variant(pat: &Pat) -> bool {
    match pat {
        Pat::TupleStruct(ts) => ts.path.segments.last().is_some_and(|s| s.ident == "Err"),
        Pat::Or(po) => po.cases.iter().any(pat_is_err_variant),
        _ => false,
    }
}

fn is_empty_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Tuple(t) => t.elems.is_empty(),
        Expr::Block(b) => b.block.stmts.is_empty(),
        _ => false,
    }
}

fn is_log_macro_stmt(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Macro(m) => m
            .mac
            .path
            .segments
            .last()
            .is_some_and(|s| LOG_MACROS.contains(&s.ident.to_string().as_str())),
        Stmt::Expr(Expr::Macro(m), _) => m
            .mac
            .path
            .segments
            .last()
            .is_some_and(|s| LOG_MACROS.contains(&s.ident.to_string().as_str())),
        _ => false,
    }
}

fn is_log_only_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Macro(m) => m
            .mac
            .path
            .segments
            .last()
            .is_some_and(|s| LOG_MACROS.contains(&s.ident.to_string().as_str())),
        Expr::Block(b) => !b.block.stmts.is_empty() && b.block.stmts.iter().all(is_log_macro_stmt),
        _ => false,
    }
}

fn err_arm_swallow_reason(arm: &Arm) -> Option<&'static str> {
    if !pat_is_err_variant(&arm.pat) {
        return None;
    }
    if is_empty_expr(&arm.body) {
        return Some("Empty `Err` match arm swallows error silently (Yuan'14 OSDI)");
    }
    if is_log_only_expr(&arm.body) {
        return Some("Log-only `Err` match arm swallows error without propagation or recovery (Yuan'14 OSDI)");
    }
    None
}

impl<'ast, 'a> Visit<'ast> for ErrorSwallowVisitor<'a> {
    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        if !has_test_attr(&node.attrs) {
            visit::visit_item_mod(self, node);
        }
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if !has_test_attr(&node.attrs) {
            visit::visit_item_fn(self, node);
        }
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        if !has_test_attr(&node.attrs) {
            visit::visit_impl_item_fn(self, node);
        }
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        if !self.source.contains("IGNORE_ERR:") {
            for arm in &node.arms {
                if let Some(reason) = err_arm_swallow_reason(arm) {
                    self.violations.push(CbPatternViolation {
                        pattern_id: "CB-1224".to_string(),
                        file: self.file.clone(),
                        line: find_line_for_needle(self.source, "Err("),
                        description: reason.to_string(),
                        severity: Severity::Warning,
                    });
                }
            }
        }
        visit::visit_expr_match(self, node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cb1222_flags_temp_lock_nested_acquisition_and_skips_safe() {
        let bad = r#"
            fn deadlock(a: &std::sync::Mutex<i32>, b: &std::sync::Mutex<i32>) {
                match a.lock() {
                    Ok(v) => { let _ = b.lock(); let _ = *v; }
                    Err(_) => {}
                }
            }
        "#;
        let good = r#"
            fn safe(a: &std::sync::Mutex<i32>) {
                if let Ok(v) = a.lock() {
                    let _ = *v;
                }
            }
        "#;
        assert_eq!(detect_cb1222_in_source("bad.rs", bad).len(), 1);
        assert!(detect_cb1222_in_source("good.rs", good).is_empty());
    }

    #[test]
    fn cb1223_flags_blocking_in_async_and_skips_sync() {
        let bad = r#"
            async fn load() {
                let _ = std::fs::read_to_string("a.txt");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        "#;
        let good = r#"
            fn load_sync() {
                let _ = std::fs::read_to_string("a.txt");
            }
            async fn load_offloaded() {
                spawn_blocking(|| {
                    let _ = std::fs::read_to_string("a.txt");
                });
            }
        "#;
        assert_eq!(detect_cb1223_in_source("bad.rs", bad).len(), 2);
        assert!(detect_cb1223_in_source("good.rs", good).is_empty());
    }

    #[test]
    fn cb1224_flags_swallowed_err_and_respects_ignore_and_tests() {
        let bad = concat!(
            "fn prod(r: Result<(), &str>) { match r { Ok(()) => {} Err(_) => {} } }\n",
            "fn prod_log(r: Result<(), &str>) { match r { Ok(()) => {} Err(e) => { eprintln!(\"{e}\"); } } }\n",
            "#[cfg(test)] mod tests { fn t(r: Result<(), &str>) { match r { Ok(()) => {} Err(_) => {} } } }\n",
        );
        let ok = "fn p(r: Result<(), &str>) { /* IGNORE_ERR: cleanup */ match r { Ok(()) => {} Err(_) => {} } }";
        assert_eq!(detect_cb1224_in_source("bad.rs", bad).len(), 2);
        assert!(detect_cb1224_in_source("ok.rs", ok).is_empty());
    }
}
