//! The names that a function declares itself: its parameters and its variables.
//!
//! Only these may differ between two renamed copies. Every other name means
//! something outside: `map(parse_a)` and `map(parse_b)` do different work.

use std::collections::HashSet;
use tree_sitter::Node;

/// Where a name is declared: the node, and its field. No field: the whole node.
const DECLARES: &[(&str, &str)] = &[
    // Rust
    ("parameter", "pattern"),
    ("let_declaration", "pattern"),
    ("let_condition", "pattern"),
    ("for_expression", "pattern"),
    ("match_pattern", ""),
    ("closure_parameters", ""),
    // Python
    ("parameters", ""),
    ("lambda_parameters", ""),
    ("assignment", "left"),
    ("for_statement", "left"),
    ("for_in_clause", "left"),
    ("named_expression", "name"),
    ("as_pattern_target", ""),
    // TypeScript and JavaScript
    ("formal_parameters", ""),
    ("arrow_function", "parameter"),
    ("variable_declarator", "name"),
    ("for_in_statement", "left"),
    ("catch_clause", "parameter"),
    // C and C++
    ("parameter_declaration", "declarator"),
    ("optional_parameter_declaration", "declarator"),
    ("declaration", "declarator"),
    ("for_range_loop", "declarator"),
    // Go
    ("parameter_declaration", "name"),
    ("variadic_parameter_declaration", "name"),
    ("short_var_declaration", "left"),
    ("range_clause", "left"),
    ("receive_statement", "left"),
    ("type_switch_statement", "alias"),
    ("var_spec", "name"),
    ("const_spec", "name"),
    // Lua
    ("variable_declaration", ""),
    ("for_generic_clause", ""),
    ("for_numeric_clause", "name"),
];

/// Parts of a declaration that only use names: `a = default`, `a: Type`, `a[size]`, `x.a = 1`.
const USES: &[&str] = &["type", "value", "right", "size", "condition", "return_type"];
const PLACES: &[&str] = &[
    "attribute",
    "subscript",
    "member_expression",
    "subscript_expression",
    "field_expression",
    "selector_expression",
    "index_expression",
    "dot_index_expression",
    "bracket_index_expression",
    "scoped_identifier",
    "expression_list",
    "type_annotation",
];

pub(super) fn bound<'a>(function: Node<'_>, source: &'a str) -> HashSet<&'a str> {
    let mut names = HashSet::new();
    let mut open = vec![(function, false)];
    while let Some((node, in_class)) = open.pop() {
        // `class A: size = 1` in a Python function gives `A` a field, not the function a variable.
        let is_field = in_class && node.kind() == "assignment";
        let in_class = match node.kind() {
            "class_definition" => true,
            "function_definition" | "lambda" => false,
            _ => in_class,
        };
        let declares = DECLARES.iter().filter(|_| !is_field);
        for (_, field) in declares.filter(|(kind, _)| *kind == node.kind()) {
            if field.is_empty() {
                declare(node, source, &mut names);
            } else {
                let mut cursor = node.walk();
                for pattern in node.children_by_field_name(field, &mut cursor) {
                    declare(pattern, source, &mut names);
                }
            }
        }
        let children = (0..node.child_count() as u32).filter_map(|i| node.child(i));
        open.extend(children.map(|child| (child, in_class)));
    }
    names
}

fn declare<'a>(pattern: Node<'_>, source: &'a str, names: &mut HashSet<&'a str>) {
    let mut open = vec![pattern];
    while let Some(node) = open.pop() {
        if node.kind() == "identifier" {
            names.insert(&source[node.byte_range()]);
        }
        // Go writes `a, b := f()` with a list of its own, and Lua `for k, v in pairs(x)`.
        let is_list = node.kind() == "expression_list" && node.id() == pattern.id();
        if PLACES.contains(&node.kind()) && !is_list {
            continue;
        }
        for i in 0..node.child_count() as u32 {
            let field = node.field_name_for_child(i);
            // `{ key: name }` declares its value.
            let is_use = field.is_some_and(|field| USES.contains(&field));
            if !is_use || node.kind() == "pair_pattern" {
                open.extend(node.child(i));
            }
        }
    }
}

#[cfg(test)]
#[path = "bound_tests.rs"]
mod tests;
