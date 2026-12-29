#![cfg_attr(coverage_nightly, coverage(off))]
//! Complexity from the syntax tree, for the languages whose grammar is in this build.
//!
//! Cyclomatic: 1, plus one for each `if`, loop, `case` with a value (or +1 total for a pure
//! value-mapping lookup `switch`/`match` with no guards and no nested control flow, GH-2849),
//! `catch`, `?:` and logical operator.
//! Cognitive: the rules of SonarSource. A branch costs 1 and its nesting below the function, `else`
//! and `else if` cost 1, a row of the same logical operator costs 1. In JavaScript and TypeScript
//! `||` and `??` cost nothing, because they are mostly default values; SonarJS does so too.
//! What is inside a nested function counts for the function around it, one level deeper.

use super::types::{FunctionInfo, Language, LanguageAnalyzer};
use crate::services::complexity::ComplexityMetrics;
use tree_sitter::Node;

/// Finds functions as `inner` does and scores them from the tree.
pub(super) struct TreeScored {
    pub inner: Box<dyn LanguageAnalyzer>,
    pub language: Language,
}

/// The grammar of a language, if this build has it.
pub(super) fn grammar(language: Language) -> Option<tree_sitter::Language> {
    match language {
        #[cfg(feature = "typescript-ast")]
        Language::JavaScript | Language::TypeScript => {
            Some(tree_sitter_typescript::LANGUAGE_TSX.into())
        }
        #[cfg(feature = "python-ast")]
        Language::Python => Some(tree_sitter_python::LANGUAGE.into()),
        // A header can be C++, and C is nearly a part of it.
        #[cfg(feature = "cpp-ast")]
        Language::C | Language::CPP => Some(tree_sitter_cpp::LANGUAGE.into()),
        #[cfg(feature = "go-ast")]
        Language::Go => Some(tree_sitter_go::LANGUAGE.into()),
        #[cfg(feature = "lua-ast")]
        Language::Lua => Some(tree_sitter_lua::LANGUAGE.into()),
        _ => None,
    }
}

fn parse(content: &str, language: Language) -> Option<tree_sitter::Tree> {
    let parse_as = |grammar: tree_sitter::Language| {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&grammar).ok()?;
        parser.parse(content, None)
    };
    let tree = parse_as(grammar(language)?)?;
    // `<T>value` is a cast in a `.ts` file and a tag in a `.tsx` file.
    #[cfg(feature = "typescript-ast")]
    if language == Language::TypeScript && tree.root_node().has_error() {
        let plain = parse_as(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        return Some(if plain.root_node().has_error() {
            tree
        } else {
            plain
        });
    }
    Some(tree)
}

impl LanguageAnalyzer for TreeScored {
    fn extract_functions(&self, content: &str) -> Vec<FunctionInfo> {
        self.inner.extract_functions(content)
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        let scores = self.score(content, std::slice::from_ref(function));
        let score = scores.into_iter().next();
        score.unwrap_or_else(|| self.inner.estimate_complexity(content, function))
    }

    fn score(&self, content: &str, functions: &[FunctionInfo]) -> Vec<ComplexityMetrics> {
        let Some(tree) = parse(content, self.language) else {
            return self.inner.score(content, functions);
        };
        let nodes = function_nodes(tree.root_node());
        let score = |function: &FunctionInfo| {
            let lines = function.line_end + 1 - function.line_start;
            if function.name == super::python::MODULE_UNIT {
                return Walk::new(content, self.language).module(tree.root_node(), lines);
            }
            match find(&nodes, content, function) {
                Some(node) => Walk::new(content, self.language).function(node, lines),
                None => self.inner.estimate_complexity(content, function),
            }
        };
        functions.iter().map(score).collect()
    }
}

/// Every function of the tree, in the order of the text.
fn function_nodes(root: Node<'_>) -> Vec<Node<'_>> {
    let mut found = Vec::new();
    let mut open = vec![root];
    while let Some(node) = open.pop() {
        if role(&node) == Role::Function {
            found.push(node);
        }
        let mut cursor = node.walk();
        open.extend(node.children(&mut cursor));
    }
    found.sort_by_key(|node| (node.start_byte(), std::cmp::Reverse(node.end_byte())));
    found
}

/// The node of a function that is known by its name and lines.
fn find<'t>(nodes: &[Node<'t>], content: &str, function: &FunctionInfo) -> Option<Node<'t>> {
    // They are in the order of their first lines.
    let from = nodes.partition_point(|node| node.start_position().row < function.line_start);
    let to = nodes.partition_point(|node| node.start_position().row <= function.line_end);
    let inside = &nodes[from..to.max(from)];
    let first = inside.first()?.start_position().row;
    let mut same_line = inside.iter().filter(|n| n.start_position().row == first);
    let name = function.name.rsplit("::").next().unwrap_or_default();
    let named = same_line.find(|node| name_of(node, content) == Some(name));
    named.or(inside.first()).copied()
}

fn name_of<'s>(node: &Node<'_>, content: &'s str) -> Option<&'s str> {
    let own = node.child_by_field_name("name");
    let name = own.or_else(|| node.parent()?.child_by_field_name("name"))?;
    content.get(name.byte_range())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Function,
    If,
    ElseIf,
    Else,
    Loop,
    Switch,
    Case,
    Catch,
    Ternary,
    Logical,
    /// `goto`, and `break` or `continue` with a label.
    Jump,
    /// The `for` and `if` of a comprehension in Python, and `a ||= b`.
    CyclomaticOnly,
    Other,
}

impl Role {
    /// Does it cost 1 in the cognitive score, and 1 for each level around it?
    fn is_structure(self) -> bool {
        matches!(self, Self::Loop | Self::Switch | Self::Catch)
    }

    /// Is everything in it one level deeper? In a loop and an `elif` that is only the body.
    fn nests(self) -> bool {
        matches!(self, Self::Function | Self::Case | Self::Catch)
    }

    /// The field with the body, where the rest is not nested.
    fn body(self) -> Option<&'static str> {
        match self {
            Self::Loop => Some("body"),
            Self::ElseIf => Some("consequence"),
            _ => None,
        }
    }
}

/// The names of the nodes in the grammars.
const ROLES: [(Role, &[&str]); 12] = [
    (
        Role::Function,
        &[
            "function_declaration",
            "function_expression",
            "generator_function",
            "generator_function_declaration",
            "arrow_function",
            "method_definition",
            "method_declaration",
            "function_definition",
            "func_literal",
            "lambda",
            "lambda_expression",
        ],
    ),
    (Role::If, &["if_statement"]),
    (Role::ElseIf, &["elif_clause", "elseif_statement"]),
    (Role::Else, &["else_clause", "else_statement"]),
    (
        Role::Loop,
        &[
            "for_statement",
            "for_in_statement",
            "for_range_loop",
            "while_statement",
            "do_statement",
            "repeat_statement",
        ],
    ),
    (
        Role::Switch,
        &[
            "switch_statement",
            "match_statement",
            "expression_switch_statement",
            "type_switch_statement",
            "select_statement",
        ],
    ),
    (
        Role::Case,
        &[
            "switch_case",
            "switch_default",
            "case_statement",
            "case_clause",
            "expression_case",
            "type_case",
            "communication_case",
            "default_case",
        ],
    ),
    (
        Role::Catch,
        &["catch_clause", "except_clause", "except_group_clause"],
    ),
    (
        Role::Ternary,
        &["ternary_expression", "conditional_expression"],
    ),
    (Role::Logical, &["binary_expression", "boolean_operator"]),
    (
        Role::Jump,
        &["goto_statement", "break_statement", "continue_statement"],
    ),
    (
        Role::CyclomaticOnly,
        &[
            "for_in_clause",
            "if_clause",
            "augmented_assignment_expression",
        ],
    ),
];

fn role(node: &Node<'_>) -> Role {
    let kind = node.kind();
    let known = ROLES.iter().find(|(_, kinds)| kinds.contains(&kind));
    // A few names say too little: `a + b` is a binary expression too.
    let counts = match kind {
        "binary_expression" | "boolean_operator" | "augmented_assignment_expression" => {
            operator(node).is_some()
        }
        "break_statement" | "continue_statement" => node.named_child_count() > 0,
        _ => node.is_named(),
    };
    known
        .filter(|_| counts)
        .map_or(Role::Other, |(role, _)| *role)
}

const OPERATORS: [(&str, [&str; 3]); 3] = [
    ("&&", ["&&", "and", "&&="]),
    ("||", ["||", "or", "||="]),
    ("??", ["??", "??=", "??"]),
];

/// The logical operator of a node.
fn operator(node: &Node<'_>) -> Option<&'static str> {
    let mut cursor = node.walk();
    let mut children = node.children(&mut cursor);
    children.find_map(|child| logical_token(&child))
}

/// The logical operator that a node is.
fn logical_token(node: &Node<'_>) -> Option<&'static str> {
    let kind = node.kind();
    let known = OPERATORS.iter().find(|(_, texts)| texts.contains(&kind));
    known
        .filter(|_| !node.is_named())
        .map(|(operator, _)| *operator)
}

/// `default:`, and in Python `case _:`.
fn is_default(node: &Node<'_>, content: &str) -> bool {
    match node.kind() {
        "switch_default" | "default_case" => true,
        "case_statement" => node.child_by_field_name("value").is_none(),
        "case_clause" => {
            let pattern = node.named_child(0);
            pattern.is_some_and(|p| content.get(p.byte_range()) == Some("_"))
        }
        _ => false,
    }
}

struct Walk<'s, 't> {
    content: &'s str,
    script: bool,
    cyclomatic: u16,
    cognitive: u16,
    deepest: u8,
    /// Nodes to visit, with their nesting. A list and not recursion: generated files nest deep.
    open: Vec<(Node<'t>, u8)>,
}

impl<'s, 't> Walk<'s, 't> {
    fn new(content: &'s str, language: Language) -> Self {
        Self {
            content,
            script: matches!(language, Language::JavaScript | Language::TypeScript),
            cyclomatic: 1,
            cognitive: 0,
            deepest: 0,
            open: Vec::new(),
        }
    }

    fn function(mut self, node: Node<'t>, lines: usize) -> ComplexityMetrics {
        self.push_children(node, |_| 0);
        self.run(lines)
    }

    /// The code outside of every function and class.
    fn module(mut self, root: Node<'t>, lines: usize) -> ComplexityMetrics {
        let mut cursor = root.walk();
        let definition = |node: &Node<'_>| {
            let kinds = [
                "function_definition",
                "class_definition",
                "decorated_definition",
            ];
            kinds.contains(&node.kind())
        };
        let code = root.children(&mut cursor).filter(|node| !definition(node));
        self.open = code.map(|node| (node, 0)).collect();
        self.run(lines)
    }

    fn run(mut self, lines: usize) -> ComplexityMetrics {
        while let Some((node, nesting)) = self.open.pop() {
            self.visit(node, nesting);
        }
        ComplexityMetrics {
            cyclomatic: self.cyclomatic.min(255),
            cognitive: self.cognitive.min(255),
            nesting_max: self.deepest,
            lines: u16::try_from(lines).unwrap_or(u16::MAX),
            halstead: None,
        }
    }

    fn push_children(&mut self, node: Node<'t>, nesting: impl Fn(&Node<'t>) -> u8) {
        let mut cursor = node.walk();
        let children = node.children(&mut cursor);
        self.open
            .extend(children.map(|child| (child, nesting(&child))));
    }

    fn branch(&mut self) {
        self.cyclomatic = self.cyclomatic.saturating_add(1);
    }

    fn costs(&mut self, points: u16) {
        self.cognitive = self.cognitive.saturating_add(points);
    }

    /// A branch that costs more the deeper it is. Returns the nesting of its body.
    fn structure(&mut self, nesting: u8) -> u8 {
        self.costs(1 + u16::from(nesting));
        let inside = nesting.saturating_add(1);
        self.deepest = self.deepest.max(inside);
        inside
    }

    fn visit(&mut self, node: Node<'t>, nesting: u8) {
        match role(&node) {
            Role::If => self.visit_if(node, nesting),
            Role::Else => self.visit_else(node, nesting),
            Role::Switch => self.visit_switch(node, nesting),
            Role::Ternary => self.visit_ternary(node, nesting),
            Role::Logical => self.visit_logical(node, nesting),
            role => self.visit_simple(node, role, nesting),
        }
    }

    fn visit_switch(&mut self, node: Node<'t>, nesting: u8) {
        if is_pure_lookup_switch(node, self.content) {
            self.branch();
            self.structure(nesting);
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if role(&child) != Role::Case && !is_switch_body_container(child.kind()) {
                    self.open.push((child, nesting));
                }
            }
        } else {
            self.visit_simple(node, Role::Switch, nesting);
        }
    }

    fn visit_simple(&mut self, node: Node<'t>, role: Role, nesting: u8) {
        let branches = [
            Role::ElseIf,
            Role::Loop,
            Role::Case,
            Role::Catch,
            Role::CyclomaticOnly,
        ];
        if branches.contains(&role) && !is_default(&node, self.content) {
            self.branch();
        }
        if role.is_structure() {
            self.structure(nesting);
        } else if matches!(role, Role::ElseIf | Role::Jump) {
            self.costs(1);
        }
        let deeper = nesting.saturating_add(1);
        match role.body() {
            Some(field) => self.push_body(node, field, nesting, deeper),
            None => self.push_children(node, |_| nesting.saturating_add(u8::from(role.nests()))),
        }
    }

    fn push_body(&mut self, node: Node<'t>, field: &str, nesting: u8, inside: u8) {
        let body = node.child_by_field_name(field);
        self.push_children(node, |child| {
            if Some(*child) == body {
                inside
            } else {
                nesting
            }
        });
    }

    fn visit_if(&mut self, node: Node<'t>, nesting: u8) {
        self.branch();
        let inside = self.structure(nesting);
        self.push_if(node, nesting, inside);
    }

    /// The parts of an `if`. Go has no node for `else`: the block or the next `if` follows it.
    fn push_if(&mut self, node: Node<'t>, nesting: u8, inside: u8) {
        let then = node.child_by_field_name("consequence");
        let mut cursor = node.walk();
        let mut after_else = false;
        for child in node.children(&mut cursor) {
            if after_else && child.is_named() && child.kind() != "comment" {
                after_else = false;
                self.visit_alternative(child, nesting);
            } else if child.kind() == "else" {
                after_else = true;
            } else {
                let is_body = Some(child) == then;
                self.open
                    .push((child, if is_body { inside } else { nesting }));
            }
        }
    }

    fn visit_else(&mut self, node: Node<'t>, nesting: u8) {
        let mut cursor = node.walk();
        let mut parts = node.named_children(&mut cursor);
        let next_if = parts.find(|child| child.kind() == "if_statement");
        // `else if` is a clause with nothing but an `if` where the language has braces.
        let braces = node.child(1).map(|child| child.id()) == next_if.map(|child| child.id());
        match next_if {
            Some(next) if braces => self.visit_alternative(next, nesting),
            _ => {
                self.costs(1);
                self.push_children(node, |_| nesting.saturating_add(1));
            }
        }
    }

    /// What follows `else`: another `if`, or a block.
    fn visit_alternative(&mut self, node: Node<'t>, nesting: u8) {
        self.costs(1);
        let inside = nesting.saturating_add(1);
        if node.kind() == "if_statement" {
            self.branch();
            self.push_if(node, nesting, inside);
        } else {
            self.open.push((node, inside));
        }
    }

    fn visit_ternary(&mut self, node: Node<'t>, nesting: u8) {
        self.branch();
        let inside = self.structure(nesting);
        // Python writes the condition second and has no name for it.
        let condition = node.child_by_field_name("condition");
        let condition = condition.or_else(|| node.named_child(1));
        self.push_children(node, |child| {
            if Some(*child) == condition {
                nesting
            } else {
                inside
            }
        });
    }

    /// A whole expression of logical operators, read from left to right.
    fn visit_logical(&mut self, node: Node<'t>, nesting: u8) {
        let mut last = "";
        let mut open = vec![node];
        while let Some(next) = open.pop() {
            let logical = role(&next) == Role::Logical;
            if logical || next.kind() == "parenthesized_expression" {
                let mut cursor = next.walk();
                let children: Vec<_> = next.children(&mut cursor).collect();
                open.extend(children.into_iter().rev());
                continue;
            }
            let Some(operator) = logical_token(&next) else {
                self.open.push((next, nesting));
                continue;
            };
            self.branch();
            let free = self.script && operator != "&&";
            if operator != last && !free {
                self.costs(1);
            }
            last = operator;
        }
    }
}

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

fn is_switch_body_container(kind: &str) -> bool {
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
fn is_pure_lookup_switch(switch_node: Node<'_>, content: &str) -> bool {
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

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
