//! The symbols of a function, for every language with a parser in this build.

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
    /// A number, a text or a truth value.
    Value(&'a str),
}

impl<'a> Token<'a> {
    pub(super) fn text(self) -> &'a str {
        match self {
            Self::Fixed(text) | Self::Name(text) | Self::Value(text) => text,
        }
    }
}

/// A text with code in it, `f"{total}"`, is read piece by piece.
fn holds_code(node: Node<'_>) -> bool {
    (0..node.child_count() as u32)
        .filter_map(|i| node.child(i))
        .any(|c| matches!(c.kind(), "interpolation" | "template_substitution"))
}

fn is_value(node: Node<'_>) -> bool {
    match node.kind() {
        "integer" | "float" | "number" | "true" | "false" | "string_content" => true,
        "string" | "template_string" => !holds_code(node),
        kind => kind.ends_with("_literal") && !kind.contains("compound"),
    }
}

/// The symbols of `function` without comments; `own` is the place of its name.
pub(super) fn tokens<'a>(
    function: Node<'_>,
    source: &'a str,
    own: Option<Node<'_>>,
) -> Vec<Token<'a>> {
    let own_text = own.map(|name| &source[name.byte_range()]);
    let (mut out, mut argument, mut cursor) = (Vec::new(), None, function.walk());
    loop {
        let node = cursor.node();
        let (kind, text) = (node.kind(), &source[node.byte_range()]);
        let mut inside = false;
        if kind.contains("comment") || kind == "visibility_modifier" {
        } else if own.is_some_and(|name| name.id() == node.id()) {
            out.push(Token::Fixed("@self"));
        } else if is_value(node) {
            out.push(Token::Value(text));
        } else if node.child_count() > 0 {
            // `f(width=3)`: the name of an argument belongs to `f`.
            if kind == "keyword_argument" {
                argument = node.child_by_field_name("name").map(|name| name.id());
            }
            inside = true;
        } else if kind == "identifier" {
            out.push(if own_text == Some(text) {
                Token::Fixed("@self")
            } else if argument == Some(node.id()) || text.starts_with(char::is_uppercase) {
                Token::Fixed(text)
            } else {
                Token::Name(text)
            });
        } else if !text.is_empty() {
            out.push(Token::Fixed(text));
        }
        if inside && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                fix_called_names(&mut out);
                return out;
            }
        }
    }
}

/// A name that is called, or that belongs to something else, is no variable.
fn fix_called_names(tokens: &mut [Token<'_>]) {
    for i in 0..tokens.len() {
        if let Token::Name(text) = tokens[i] {
            let next = tokens.get(i + 1).map(|t| t.text());
            let before = i.checked_sub(1).map(|b| tokens[b].text());
            if matches!(next, Some("(" | "!" | "::"))
                || matches!(before, Some("." | "::" | "->" | "?."))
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
mod tests;
