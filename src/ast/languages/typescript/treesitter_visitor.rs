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
}
