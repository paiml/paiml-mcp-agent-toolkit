#![cfg_attr(coverage_nightly, coverage(off))]
//! Call-edge extraction for dependency graphs.
//!
//! Defect #653: `pmat analyze dag --dag-type call-graph` emitted a graph with zero
//! edges for every project, because nothing in the pipeline ever produced an
//! `EdgeType::Calls` edge — `DagBuilder` only ever looked at `use`/`impl` items, and
//! `build_context_graph` left edge extraction as a TODO. This module walks the Rust
//! sources that back the graph's function nodes and records the calls it can resolve
//! to a function node that actually exists.
//!
//! Resolution is deliberately conservative: a callee that matches several project
//! functions and cannot be disambiguated by file produces **no** edge, because a
//! guessed edge is worse than a missing one.

use crate::models::dag::{DependencyGraph, Edge, EdgeType, NodeInfo, NodeType};
use crate::services::source_line_index::FunctionSpans;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use syn::visit::Visit;

/// Add `EdgeType::Calls` edges to `graph` for every resolvable Rust call.
///
/// The items of a file name its free functions only, so this adds the nodes of the methods, too (GH-2747).
///
/// `root` is the analyzed project root, used to locate sources whose recorded
/// path is relative. Returns the number of edges added.
pub fn add_call_edges(graph: &mut DependencyGraph, root: &Path) -> usize {
    let mut calls_by_file = BTreeMap::new();
    for (file_path, module) in rust_files(graph) {
        let Some(source) = read_source(&file_path, root) else {
            continue;
        };
        let found = collect_calls(&source);
        if let Some(module) = module {
            add_methods(graph, &module, found.methods);
        }
        calls_by_file.insert(file_path, found.calls);
    }
    let functions_by_file = index_functions_by_file(graph);
    let functions_by_name = index_functions_by_name(graph);

    let existing: HashSet<(String, String)> = graph
        .edges
        .iter()
        .filter(|e| e.edge_type == EdgeType::Calls)
        .map(|e| (e.from.clone(), e.to.clone()))
        .collect();
    let mut seen = existing;
    let mut added = 0;

    for (file_path, local_functions) in &functions_by_file {
        for (caller, callee) in calls_by_file.remove(file_path).unwrap_or_default() {
            let Some(from) = local_functions.get(&caller) else {
                continue;
            };
            let Some(to) = resolve_callee(&callee, local_functions, &functions_by_name) else {
                continue;
            };
            if from == &to || !seen.insert((from.clone(), to.clone())) {
                continue;
            }
            graph.add_edge(Edge {
                from: from.clone(),
                to,
                edge_type: EdgeType::Calls,
                weight: 1,
            });
            added += 1;
        }
    }

    added
}

/// The Rust files with their module node, ordered for deterministic output.
fn rust_files(graph: &DependencyGraph) -> BTreeMap<String, Option<NodeInfo>> {
    let mut files = BTreeMap::new();
    for node in graph
        .nodes
        .values()
        .filter(|n| n.file_path.ends_with(".rs"))
    {
        let module = files.entry(node.file_path.clone()).or_insert(None);
        // `mod b;` has a module node as well: `src_main::b`.
        if node.node_type == NodeType::Module && !node.id.contains("::") {
            *module = Some(node.clone());
        }
    }
    files
}

fn add_methods(graph: &mut DependencyGraph, module: &NodeInfo, methods: Vec<(String, usize)>) {
    for (label, line_number) in methods {
        let id = format!("{}::{label}", module.id);
        // `impl Debug for A` and `impl Display for A` both have a method `A::fmt`.
        if graph.nodes.contains_key(&id) {
            continue;
        }
        let mut node = NodeInfo {
            id,
            label,
            node_type: NodeType::Function,
            line_number,
            complexity: 1,
            ..module.clone()
        };
        let changed = [
            ("display_name", node.label.clone()),
            ("node_type", "Function".to_string()),
            ("line_number", line_number.to_string()),
            ("complexity", "1".to_string()),
            ("complexity_source", "not-measured".to_string()),
        ];
        node.metadata
            .extend(changed.map(|(key, value)| (key.to_string(), value)));
        graph.add_node(node);
    }
}

/// file path -> (function label -> node id), ordered for deterministic output
fn index_functions_by_file(graph: &DependencyGraph) -> BTreeMap<String, HashMap<String, String>> {
    let mut by_file: BTreeMap<String, HashMap<String, String>> = BTreeMap::new();

    for node in graph.nodes.values() {
        if node.node_type != NodeType::Function || !node.file_path.ends_with(".rs") {
            continue;
        }
        by_file
            .entry(node.file_path.clone())
            .or_default()
            .insert(node.label.clone(), node.id.clone());
    }

    by_file
}

/// function label -> every node id declaring it (used to detect ambiguity)
fn index_functions_by_name(graph: &DependencyGraph) -> HashMap<String, Vec<String>> {
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();

    for node in graph.nodes.values() {
        if node.node_type == NodeType::Function {
            by_name
                .entry(node.label.clone())
                .or_default()
                .push(node.id.clone());
        }
    }

    by_name
}

fn read_source(file_path: &str, root: &Path) -> Option<String> {
    let direct = PathBuf::from(file_path);
    let candidate = if direct.exists() {
        direct
    } else {
        root.join(file_path)
    };
    std::fs::read_to_string(candidate).ok()
}

/// Prefer a callee declared in the same file; otherwise accept a project-wide
/// match only when it is unique.
fn resolve_callee(
    callee: &str,
    local_functions: &HashMap<String, String>,
    functions_by_name: &HashMap<String, Vec<String>>,
) -> Option<String> {
    if let Some(id) = local_functions.get(callee) {
        return Some(id.clone());
    }
    match functions_by_name.get(callee) {
        Some(candidates) if candidates.len() == 1 => Some(candidates[0].clone()),
        _ => None,
    }
}

/// Read the methods of a Rust file, and `(enclosing function, called function)` pairs.
fn collect_calls(source: &str) -> CallCollector {
    let mut collector = CallCollector {
        spans: FunctionSpans::from_source(source),
        ..CallCollector::default()
    };
    if let Ok(file) = syn::parse_file(source) {
        collector.visit_file(&file);
    }
    collector
}

#[derive(Default)]
struct CallCollector {
    /// The lines of the functions that are still to come.
    spans: FunctionSpans,
    /// The type or trait whose methods are being read.
    owner: Option<String>,
    enclosing: Vec<String>,
    /// How many `mod name { … }` are around. Nothing in them has a node.
    inline_modules: usize,
    /// `Type::method` and its line.
    methods: Vec<(String, usize)>,
    calls: Vec<(String, String)>,
}

impl CallCollector {
    fn record(&mut self, callee: String) {
        if let (Some(caller), 0) = (self.enclosing.last(), self.inline_modules) {
            self.calls.push((caller.clone(), callee));
        }
    }

    fn enter(&mut self, signature: &syn::Signature) {
        let name = signature.ident.to_string();
        let line = self.spans.take(&name).map_or(0, |span| span.start as usize);
        let Some(owner) = &self.owner else {
            return self.enclosing.push(name);
        };
        let name = format!("{owner}::{name}");
        if self.inline_modules == 0 {
            self.methods.push((name.clone(), line));
        }
        self.enclosing.push(name);
    }

    /// `helper` for `helper()` and `module::helper()`, `Type::new` for `Type::new()` and `Self::new()`.
    fn callee(&self, call: &syn::ExprPath) -> Option<String> {
        if call.qself.is_some() {
            return None;
        }
        let mut segments = call.path.segments.iter().rev().map(|s| s.ident.to_string());
        let name = segments.next()?;
        let owner = match segments.next() {
            Some(first) if first == "Self" => self.owner.clone()?,
            Some(first) if first.starts_with(char::is_uppercase) => first,
            _ => return Some(name),
        };
        Some(format!("{owner}::{name}"))
    }
}

impl<'ast> Visit<'ast> for CallCollector {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.inline_modules += 1;
        syn::visit::visit_item_mod(self, node);
        self.inline_modules -= 1;
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let owner = match &*node.self_ty {
            syn::Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        };
        // `impl T for [u8]`: this type has no name.
        let outer = self.owner.replace(owner.unwrap_or_else(|| "_".to_string()));
        syn::visit::visit_item_impl(self, node);
        self.owner = outer;
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        let outer = self.owner.replace(node.ident.to_string());
        syn::visit::visit_item_trait(self, node);
        self.owner = outer;
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        // A function inside of a method is not a method.
        let owner = self.owner.take();
        self.enter(&node.sig);
        syn::visit::visit_item_fn(self, node);
        self.enclosing.pop();
        self.owner = owner;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.enter(&node.sig);
        syn::visit::visit_impl_item_fn(self, node);
        self.enclosing.pop();
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if node.default.is_some() {
            self.enter(&node.sig);
            syn::visit::visit_trait_item_fn(self, node);
            self.enclosing.pop();
        }
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = node.func.as_ref() {
            if let Some(callee) = self.callee(path) {
                self.record(callee);
            }
        }
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        // Other receivers are untyped here, so matching `x.build()` to a function named `build` would
        // fabricate edges.
        let on_self =
            matches!(&*node.receiver, syn::Expr::Path(path) if path.path.is_ident("self"));
        if let (true, Some(owner)) = (on_self, &self.owner) {
            self.record(format!("{owner}::{}", node.method));
        }
        syn::visit::visit_expr_method_call(self, node);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use rustc_hash::FxHashMap;

    fn function_node(id: &str, label: &str, file: &str) -> NodeInfo {
        NodeInfo {
            id: id.to_string(),
            label: label.to_string(),
            node_type: NodeType::Function,
            file_path: file.to_string(),
            line_number: 1,
            complexity: 1,
            metadata: FxHashMap::default(),
        }
    }

    #[test]
    fn test_collect_calls_finds_direct_calls() {
        let calls = collect_calls("fn main() { helper_one(); helper_two(); }").calls;
        assert_eq!(
            calls,
            vec![
                ("main".to_string(), "helper_one".to_string()),
                ("main".to_string(), "helper_two".to_string()),
            ]
        );
    }

    #[test]
    fn test_collect_calls_uses_last_path_segment() {
        let calls = collect_calls("fn main() { helper::helper_one(); }").calls;
        assert_eq!(calls, vec![("main".to_string(), "helper_one".to_string())]);
    }

    #[test]
    fn test_collect_calls_ignores_method_calls() {
        let calls = collect_calls("fn main() { let x = 1; x.build(); }").calls;
        assert!(calls.is_empty());
    }

    /// Regression test for #653: a project where main() calls helper_one() must
    /// produce a Calls edge, not the observed "0 edges".
    #[test]
    fn test_add_call_edges_produces_edges() {
        let dir = tempfile::tempdir().expect("tempdir");
        let main_rs = dir.path().join("main.rs");
        std::fs::write(&main_rs, "fn main() { helper_one(); }\n").expect("write");
        let helper_rs = dir.path().join("helper.rs");
        std::fs::write(&helper_rs, "pub fn helper_one() {}\n").expect("write");

        let mut graph = DependencyGraph::new();
        graph.add_node(function_node(
            "main_main",
            "main",
            &main_rs.display().to_string(),
        ));
        graph.add_node(function_node(
            "helper_helper_one",
            "helper_one",
            &helper_rs.display().to_string(),
        ));

        let added = add_call_edges(&mut graph, dir.path());

        assert_eq!(added, 1);
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].from, "main_main");
        assert_eq!(graph.edges[0].to, "helper_helper_one");
        assert_eq!(graph.edges[0].edge_type, EdgeType::Calls);
    }

    /// output_derived_from_input: no sources, no edges.
    #[test]
    fn test_add_call_edges_empty_graph() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut graph = DependencyGraph::new();
        assert_eq!(add_call_edges(&mut graph, dir.path()), 0);
        assert!(graph.edges.is_empty());
    }

    /// An ambiguous callee must produce no edge rather than a guessed one.
    #[test]
    fn test_add_call_edges_skips_ambiguous_callees() {
        let dir = tempfile::tempdir().expect("tempdir");
        let caller_rs = dir.path().join("caller.rs");
        std::fs::write(&caller_rs, "fn go() { shared(); }\n").expect("write");
        let a_rs = dir.path().join("a.rs");
        std::fs::write(&a_rs, "pub fn shared() {}\n").expect("write");
        let b_rs = dir.path().join("b.rs");
        std::fs::write(&b_rs, "pub fn shared() {}\n").expect("write");

        let mut graph = DependencyGraph::new();
        graph.add_node(function_node(
            "caller_go",
            "go",
            &caller_rs.display().to_string(),
        ));
        graph.add_node(function_node(
            "a_shared",
            "shared",
            &a_rs.display().to_string(),
        ));
        graph.add_node(function_node(
            "b_shared",
            "shared",
            &b_rs.display().to_string(),
        ));

        assert_eq!(add_call_edges(&mut graph, dir.path()), 0);
        assert!(graph.edges.is_empty());
    }

    /// GH-2747: a method had no node, and `Vec::new()` was a call of any function `new`.
    #[test]
    fn methods_have_a_node_and_call_each_other() {
        let dir = tempfile::tempdir().expect("tempdir");
        let code = "struct A;\nimpl A {\n    fn new() -> Self { Self::check(); A }\n    fn run(&self) {\n        \
                    self.stop();\n        helper();\n        let v = Vec::new();\n        v.stop();\n    }\n    \
                    fn stop(&self) {}\n    fn check() {}\n}\nfn helper() { A::new(); m::new(); }\nfn new() {}\n\
                    mod m {\n    fn helper() { stop() }\n    impl B { fn b() {} }\n}\nfn stop() {}\nimpl T for [u8] { fn stop(&self) { new() } }\n";
        std::fs::write(dir.path().join("a.rs"), code).expect("write");
        let mut graph = DependencyGraph::new();
        let mut module = function_node("a", "a", "a.rs");
        (module.node_type, module.line_number) = (NodeType::Module, 0);
        graph.add_node(module);
        for name in ["helper", "new", "stop"] {
            graph.add_node(function_node(&format!("a::{name}"), name, "a.rs"));
        }

        add_call_edges(&mut graph, dir.path());

        let edges = graph.edges.iter().map(|e| (e.from.as_str(), e.to.as_str()));
        let expected = [
            ("a::A::new", "a::A::check"),
            ("a::A::run", "a::A::stop"),
            ("a::A::run", "a::helper"),
            ("a::helper", "a::A::new"),
            ("a::helper", "a::new"),
            ("a::_::stop", "a::new"),
        ];
        assert_eq!(edges.collect::<Vec<_>>(), expected);
        let methods = graph.nodes.values().filter(|n| n.label.contains("::"));
        let mut methods: Vec<_> = methods.map(|n| (n.line_number, n.label.as_str())).collect();
        methods.sort_unstable();
        let expected = [
            (3, "A::new"),
            (4, "A::run"),
            (10, "A::stop"),
            (11, "A::check"),
            (20, "_::stop"),
        ];
        assert_eq!(methods, expected);
    }
}
