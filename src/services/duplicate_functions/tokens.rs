//! The symbols of a function, for every language with a parser in this build.

use super::bound::bound;
use std::collections::HashSet;
use tree_sitter::{Language, Node};

/// The parser for files with this ending, and what it calls a function.
pub(super) fn grammar(ending: &str) -> Option<(Language, &'static [&'static str])> {
    Some(match ending {
        #[cfg(feature = "rust-ast")]
        "rs" => (tree_sitter_rust::LANGUAGE.into(), &["function_item"]),
        #[cfg(feature = "python-ast")]
        "py" | "pyi" => (
            tree_sitter_python::LANGUAGE.into(),
            &["function_definition"],
        ),
        #[cfg(feature = "typescript-ast")]
        "ts" | "mts" | "cts" => (tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), SCRIPT),
        #[cfg(feature = "typescript-ast")]
        "tsx" => (tree_sitter_typescript::LANGUAGE_TSX.into(), SCRIPT),
        #[cfg(feature = "typescript-ast")]
        "js" | "jsx" | "mjs" | "cjs" => (tree_sitter_javascript::LANGUAGE.into(), SCRIPT),
        #[cfg(feature = "c-ast")]
        "c" => (tree_sitter_c::LANGUAGE.into(), &["function_definition"]),
        #[cfg(feature = "cpp-ast")]
        "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => {
            (tree_sitter_cpp::LANGUAGE.into(), &["function_definition"])
        }
        #[cfg(feature = "lua-ast")]
        "lua" => (
            tree_sitter_lua::LANGUAGE.into(),
            &["function_declaration", "function_definition"],
        ),
        #[cfg(feature = "go-ast")]
        "go" => (
            tree_sitter_go::LANGUAGE.into(),
            &["function_declaration", "method_declaration"],
        ),
        _ => return None,
    })
}

#[cfg(feature = "typescript-ast")]
const SCRIPT: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "arrow_function",
    "method_definition",
];

/// One symbol of a function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Token<'a> {
    /// Must be the same in both functions.
    Fixed(&'a str),
    /// The name of a variable.
    Name(&'a str),
    /// Its sort, and a number, a text or a truth value.
    Value(&'static str, &'a str),
}

impl<'a> Token<'a> {
    pub(super) fn text(self) -> &'a str {
        match self {
            Self::Fixed(text) | Self::Name(text) | Self::Value(_, text) => text,
        }
    }
}

/// A text with code in it, `f"{total}"`, is read piece by piece.
fn holds_code(node: Node<'_>) -> bool {
    (0..node.child_count() as u32)
        .filter_map(|i| node.child(i))
        .any(|c| matches!(c.kind(), "interpolation" | "template_substitution"))
}

/// The kinds of node that are one value, and its sort: a text cannot replace a number.
/// Named one by one, because `func_literal` and `composite_literal` hold code.
const VALUES: &[(&str, &[&str])] = &[
    ("#bool", &["true", "false", "boolean_literal"]),
    ("#regex", &["regex"]),
    ("#character", &["char_literal", "rune_literal"]),
    (
        "#number",
        &[
            "integer",
            "float",
            "number",
            "integer_literal",
            "float_literal",
            "negative_literal",
            "number_literal",
            "int_literal",
            "imaginary_literal",
        ],
    ),
    (
        "#text",
        &[
            "string",
            "string_content",
            "string_fragment",
            "template_string",
            "string_literal",
            "raw_string_literal",
            "interpreted_string_literal",
        ],
    ),
];

/// The sort of value that `node` is, if it is one. `b"a"` is not a text but bytes.
fn value(node: Node<'_>, source: &str) -> Option<&'static str> {
    let is_one = |kinds: &[&str]| kinds.contains(&node.kind()) && !holds_code(node);
    let (sort, _) = VALUES.iter().find(|(_, kinds)| is_one(kinds))?;
    let before_quote = source[node.byte_range()].split(['"', '\'']).next();
    let is_bytes =
        *sort == "#text" && before_quote.is_some_and(|p| p.len() < 3 && p.contains(['b', 'B']));
    Some(if is_bytes { "#bytes" } else { sort })
}

/// The symbols of `function` without comments; `own` is the place of its name.
pub(super) fn tokens<'a>(
    function: Node<'_>,
    source: &'a str,
    own: Option<Node<'_>>,
) -> Vec<Token<'a>> {
    let declared = bound(function, source);
    let (mut out, mut open, mut cursor) = (Vec::new(), vec![function], function.walk());
    while let Some(node) = open.pop() {
        if node.kind().contains("comment") || node.kind() == "visibility_modifier" {
            continue;
        }
        if let Some(token) = token(node, source, own, &declared) {
            out.push(token);
            continue;
        }
        let children = open.len();
        open.extend(node.children(&mut cursor));
        open[children..].reverse();
    }
    fix_parts(&mut out);
    out
}

/// The symbol that `node` is, or `None` if it holds several or none.
fn token<'a>(
    node: Node<'_>,
    source: &'a str,
    own: Option<Node<'_>>,
    declared: &HashSet<&str>,
) -> Option<Token<'a>> {
    let text = &source[node.byte_range()];
    if own.is_some_and(|name| name.id() == node.id()) {
        return Some(Token::Fixed("@self"));
    }
    if let Some(sort) = value(node, source) {
        return Some(Token::Value(sort, text));
    }
    if node.child_count() > 0 || text.is_empty() {
        return None;
    }
    if node.kind() != "identifier" {
        return Some(Token::Fixed(text));
    }
    if own.is_some_and(|name| &source[name.byte_range()] == text) {
        return Some(Token::Fixed("@self"));
    }
    let is_variable = declared.contains(text) && !is_argument_name(node);
    Some(if is_variable {
        Token::Name(text)
    } else {
        Token::Fixed(text)
    })
}

/// `f(width=3)`: the name of an argument belongs to `f`.
fn is_argument_name(node: Node<'_>) -> bool {
    let call = node.parent().filter(|p| p.kind() == "keyword_argument");
    let name = call.and_then(|p| p.child_by_field_name("name"));
    name.is_some_and(|name| name.id() == node.id())
}

/// `x.total` and `m::total` name a part of something, also if `total` is a variable.
fn fix_parts(tokens: &mut [Token<'_>]) {
    for i in 0..tokens.len() {
        if let Token::Name(text) = tokens[i] {
            let next = tokens.get(i + 1).map(|t| t.text());
            let before = i.checked_sub(1).map(|b| tokens[b].text());
            if matches!(next, Some("!" | "::")) || matches!(before, Some("." | "::" | "->" | "?."))
            {
                tokens[i] = Token::Fixed(text);
            }
        }
    }
}

/// Where the name of `function` stands. C hides it inside its declarators.
pub(super) fn name_of(function: Node<'_>) -> Option<Node<'_>> {
    if let Some(name) = function.child_by_field_name("name") {
        return Some(name);
    }
    let mut at = function.child_by_field_name("declarator")?;
    while let Some(inner) = at.child_by_field_name("declarator") {
        at = inner;
    }
    Some(at)
}

/// `const total = (a, b) => ...`: the name stands in front of the function.
pub(super) fn assigned_name(function: Node<'_>) -> Option<Node<'_>> {
    let parent = function.parent()?;
    ["name", "key", "left"]
        .into_iter()
        .find_map(|field| parent.child_by_field_name(field))
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
pub(super) mod tests;
