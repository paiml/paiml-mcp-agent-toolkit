//! Pure `tree-sitter` TypeScript / JavaScript AST visitor (#2526).
//!
//! Default backend for `TypeScriptStrategy` and `JavaScriptStrategy`, replacing
//! `swc_ecma_*` in the default feature set while preserving the same `AstDag`
//! node kinds (`Function`, `Class`, `Type`, `Import`, `CONTROL_FLOW`).

use anyhow::{anyhow, Result};
use tree_sitter::{Node, Parser};

use crate::ast::core::{
    AstDag, AstKind, ClassKind, FunctionKind, ImportKind, Language, NodeFlags, StmtKind, TypeKind,
    UnifiedAstNode,
};

/// Parse TypeScript, TSX, JavaScript, or JSX source into a unified `AstDag`.
pub(crate) fn parse_to_dag(content: &str, filename: &str, language: Language) -> Result<AstDag> {
    let mut parser = Parser::new();
    let ts_lang = select_language(filename, language);
    parser
        .set_language(&ts_lang)
        .map_err(|e| anyhow!("tree-sitter language error: {e}"))?;
    let tree = parser
        .parse(content, None)
        .ok_or_else(|| anyhow!("tree-sitter failed to parse {filename}"))?;
    let mut dag = AstDag::new();
    walk_node(tree.root_node(), language, None, &mut dag);
    Ok(dag)
}

/// Extract named `AstItem`s (functions, methods, classes, interfaces) via tree-sitter (#2526).
pub(crate) fn extract_ast_items(
    content: &str,
    filename: &str,
    language: Language,
) -> Vec<crate::services::context::AstItem> {
    let mut parser = Parser::new();
    let ts_lang = select_language(filename, language);
    if parser.set_language(&ts_lang).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(content, None) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    collect_items(tree.root_node(), content.as_bytes(), &mut items);
    items
}

fn node_name<'a>(node: Node<'_>, src: &'a [u8]) -> Option<&'a str> {
    node.child_by_field_name("name")
        .and_then(|n| n.utf8_text(src).ok())
}

fn is_async_node(node: Node<'_>, src: &[u8]) -> bool {
    node.utf8_text(src)
        .is_ok_and(|t| t.trim_start().starts_with("async "))
}

fn push_named_fn(
    node: Node<'_>,
    src: &[u8],
    line: usize,
    out: &mut Vec<crate::services::context::AstItem>,
) {
    if let Some(name) = node_name(node, src) {
        out.push(crate::services::context::AstItem::Function {
            name: name.to_string(),
            visibility: "public".to_string(),
            is_async: is_async_node(node, src),
            line,
        });
    }
}

fn push_var_fn(
    node: Node<'_>,
    src: &[u8],
    line: usize,
    out: &mut Vec<crate::services::context::AstItem>,
) {
    let (Some(name), Some(val)) = (node_name(node, src), node.child_by_field_name("value")) else {
        return;
    };
    if matches!(val.kind(), "arrow_function" | "function_expression") {
        out.push(crate::services::context::AstItem::Function {
            name: name.to_string(),
            visibility: "public".to_string(),
            is_async: is_async_node(val, src),
            line,
        });
    }
}

fn push_named_type(
    node: Node<'_>,
    src: &[u8],
    line: usize,
    out: &mut Vec<crate::services::context::AstItem>,
) {
    if let Some(name) = node_name(node, src) {
        out.push(crate::services::context::AstItem::Struct {
            name: name.to_string(),
            visibility: "public".to_string(),
            fields_count: 0,
            derives: vec![],
            line,
        });
    }
}

fn collect_items(node: Node<'_>, src: &[u8], out: &mut Vec<crate::services::context::AstItem>) {
    let line = node.start_position().row + 1;
    match node.kind() {
        "function_declaration" | "generator_function_declaration" | "method_definition" => {
            push_named_fn(node, src, line, out);
        }
        "variable_declarator" => push_var_fn(node, src, line, out),
        "class_declaration" | "abstract_class_declaration" | "interface_declaration" => {
            push_named_type(node, src, line, out);
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_items(child, src, out);
    }
}

fn select_language(filename: &str, language: Language) -> tree_sitter::Language {
    match language {
        Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        _ if filename.ends_with(".tsx") => tree_sitter_typescript::LANGUAGE_TSX.into(),
        _ => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
    }
}

const NODE_KIND_MAP: &[(&str, AstKind, Option<u8>)] = &[
    (
        "import_statement",
        AstKind::Import(ImportKind::Module),
        Some(NodeFlags::IMPORT),
    ),
    (
        "function_declaration",
        AstKind::Function(FunctionKind::Regular),
        None,
    ),
    (
        "generator_function_declaration",
        AstKind::Function(FunctionKind::Regular),
        None,
    ),
    (
        "function_expression",
        AstKind::Function(FunctionKind::Regular),
        None,
    ),
    (
        "arrow_function",
        AstKind::Function(FunctionKind::Lambda),
        None,
    ),
    (
        "method_definition",
        AstKind::Function(FunctionKind::Method),
        None,
    ),
    (
        "class_declaration",
        AstKind::Class(ClassKind::Regular),
        None,
    ),
    (
        "abstract_class_declaration",
        AstKind::Class(ClassKind::Regular),
        None,
    ),
    ("class", AstKind::Class(ClassKind::Regular), None),
    (
        "interface_declaration",
        AstKind::Type(TypeKind::Interface),
        None,
    ),
    (
        "type_alias_declaration",
        AstKind::Type(TypeKind::Alias),
        None,
    ),
    ("enum_declaration", AstKind::Type(TypeKind::Enum), None),
    (
        "if_statement",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
    (
        "while_statement",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
    (
        "do_statement",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
    (
        "for_statement",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
    (
        "for_in_statement",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
    (
        "switch_statement",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
    (
        "catch_clause",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
    (
        "ternary_expression",
        AstKind::Statement(StmtKind::If),
        Some(NodeFlags::CONTROL_FLOW),
    ),
];

fn classify_node(kind: &str) -> Option<(AstKind, Option<u8>)> {
    NODE_KIND_MAP
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map(|(_, ast_kind, flag)| (ast_kind.clone(), *flag))
}

fn walk_node(node: Node<'_>, language: Language, parent: Option<u32>, dag: &mut AstDag) {
    let next_parent = if let Some((ast_kind, flag)) = classify_node(node.kind()) {
        let mut unified = UnifiedAstNode::new(ast_kind, language);
        if let Some(p) = parent {
            unified.parent = p;
        }
        if let Some(f) = flag {
            unified.flags.set(f);
        }
        Some(dag.add_node(unified))
    } else {
        parent
    };

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_node(child, language, next_parent, dag);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_typescript_and_javascript_to_dag() {
        let ts_src = r#"
import { foo } from './foo';
export interface Greeter { greet(name: string): string; }
export class App implements Greeter {
    greet(name: string): string {
        if (name.length > 0) { return `hi ${name}`; }
        return 'hi';
    }
}
const arrow = (x: number) => x > 0 ? x : -x;
"#;
        let dag = parse_to_dag(ts_src, "app.ts", Language::TypeScript).expect("parse ts");
        assert!(
            dag.nodes.len() >= 6,
            "expected >= 6 nodes, got {}",
            dag.nodes.len()
        );

        let js_src = "import x from 'y'; function f(a) { for (let i = 0; i < a; i++) {} }";
        let js_dag = parse_to_dag(js_src, "app.js", Language::JavaScript).expect("parse js");
        assert!(js_dag.nodes.len() >= 3);
    }

    #[test]
    fn extracts_functions_methods_and_types() {
        use crate::services::context::AstItem;
        let src = "class App { greet() {} }\ninterface Face {}\nasync function load() {}\nconst arrow = () => 1;\nconst count = 1;\n";
        let found: Vec<(String, bool, usize)> =
            extract_ast_items(src, "app.ts", Language::TypeScript)
                .into_iter()
                .filter_map(|item| match item {
                    AstItem::Function {
                        name,
                        is_async,
                        line,
                        ..
                    } => Some((name, is_async, line)),
                    AstItem::Struct { name, line, .. } => Some((name, false, line)),
                    _ => None,
                })
                .collect();
        let expected = [
            ("App", false, 1),
            ("greet", false, 1),
            ("Face", false, 2),
            ("load", true, 3),
            ("arrow", false, 4),
        ];
        assert_eq!(found, expected.map(|(n, a, l)| (n.to_string(), a, l)));
    }
}
