//! Pure lookup-table `switch`/`match` classification for tree-sitter complexity (GH-2849).

use super::{is_default, role, Role};
use tree_sitter::Node;

fn is_control_flow_role(r: Role) -> bool {
    matches!(
        r,
        Role::If
            | Role::ElseIf
            | Role::Loop
            | Role::Switch
            | Role::Catch
            | Role::Ternary
            | Role::Logical
            | Role::CyclomaticOnly
            | Role::Function
    )
}

pub(super) fn is_switch_body_container(kind: &str) -> bool {
    matches!(kind, "switch_body" | "compound_statement" | "block")
}

fn is_stmt_wrapper_kind(kind: &str) -> bool {
    matches!(
        kind,
        "block" | "statement_block" | "compound_statement" | "statement_list"
    )
}

fn is_case_ignored_child(field_name: Option<&str>, child: Node<'_>) -> bool {
    matches!(field_name, Some("value" | "type"))
        || matches!(
            child.kind(),
            "comment" | "break_statement" | "case_pattern" | "expression_list"
        )
}

fn is_case_terminator(node: Node<'_>) -> bool {
    if matches!(
        node.kind(),
        "break_statement" | "return_statement" | "throw_statement"
    ) {
        return true;
    }
    node.kind() == "expression_statement"
        && node
            .named_child(0)
            .is_some_and(|ch| ch.kind() == "throw_expression")
}

fn has_following_arm(case_node: Node<'_>) -> bool {
    let mut next = case_node.next_named_sibling();
    while let Some(sib) = next {
        if sib.kind() != "comment" {
            return true;
        }
        next = sib.next_named_sibling();
    }
    false
}

fn collect_case_body_children<'a>(case_node: Node<'a>) -> (Vec<Node<'a>>, bool) {
    let mut cursor = case_node.walk();
    let mut body = Vec::new();
    let mut has_terminator = false;
    if !cursor.goto_first_child() {
        return (body, has_terminator);
    }
    loop {
        let child = cursor.node();
        has_terminator |= is_case_terminator(child);
        if child.is_named() && !is_case_ignored_child(cursor.field_name(), child) {
            body.push(child);
        }
        if !cursor.goto_next_sibling() {
            break;
        }
    }
    (body, has_terminator)
}

fn push_wrapper_children<'a>(node: Node<'a>, stack: &mut Vec<Node<'a>>, has_terminator: &mut bool) {
    let mut bc = node.walk();
    for ch in node.named_children(&mut bc) {
        *has_terminator |= is_case_terminator(ch);
        if !matches!(ch.kind(), "comment" | "break_statement") {
            stack.push(ch);
        }
    }
}

fn count_case_stmts_and_terminator(case_node: Node<'_>) -> (usize, bool) {
    let (mut stack, mut has_terminator) = collect_case_body_children(case_node);
    let mut stmts = 0usize;
    while let Some(node) = stack.pop() {
        has_terminator |= is_case_terminator(node);
        if is_stmt_wrapper_kind(node.kind()) {
            push_wrapper_children(node, &mut stack, &mut has_terminator);
        } else {
            stmts += 1;
        }
    }
    (stmts, has_terminator)
}

fn case_is_pure_lookup_arm(case_node: Node<'_>) -> bool {
    if subtree_has_control_flow(case_node) {
        return false;
    }
    let (stmts, has_terminator) = count_case_stmts_and_terminator(case_node);
    let fallthrough_lang = matches!(
        case_node.kind(),
        "switch_case" | "switch_default" | "case_statement"
    );
    stmts <= 1
        && !(fallthrough_lang && has_following_arm(case_node) && stmts == 1 && !has_terminator)
}

fn subtree_has_control_flow(root: Node<'_>) -> bool {
    let mut stack = vec![root];
    while let Some(cur) = stack.pop() {
        let mut c = cur.walk();
        for ch in cur.children(&mut c) {
            if is_control_flow_role(role(&ch)) || ch.kind() == "if_clause" {
                return true;
            }
            stack.push(ch);
        }
    }
    false
}

fn inspect_switch_child<'a>(
    cur: Node<'a>,
    switch_node: Node<'a>,
    ch: Node<'a>,
    content: &str,
    saw_valued_case: &mut bool,
    stack: &mut Vec<Node<'a>>,
) -> bool {
    if role(&ch) == Role::Case {
        *saw_valued_case |= !is_default(&ch, content);
        return case_is_pure_lookup_arm(ch);
    }
    if is_switch_body_container(ch.kind()) {
        stack.push(ch);
        return true;
    }
    !(cur != switch_node && ch.is_named() && ch.kind() != "comment")
}

fn is_non_lookup_switch_kind(switch_node: Node<'_>) -> bool {
    switch_node.kind() == "select_statement"
        || (switch_node.kind() == "expression_switch_statement"
            && switch_node.child_by_field_name("value").is_none())
}

/// GH-2849: A `switch`/`match` where every arm (including `default`) has no
/// guard, no fallthrough side-effects, and at most one expression/return
/// statement with zero nested control flow is a pure lookup table (+1
/// cyclomatic total across Rust, Go, TS/JS, Python, C, C++).
pub(super) fn is_pure_lookup_switch(switch_node: Node<'_>, content: &str) -> bool {
    if is_non_lookup_switch_kind(switch_node) {
        return false;
    }
    let mut saw_valued_case = false;
    let mut stack = vec![switch_node];
    while let Some(cur) = stack.pop() {
        let mut c = cur.walk();
        let ok = cur.children(&mut c).all(|ch| {
            inspect_switch_child(
                cur,
                switch_node,
                ch,
                content,
                &mut saw_valued_case,
                &mut stack,
            )
        });
        if !ok {
            return false;
        }
    }
    saw_valued_case
}
