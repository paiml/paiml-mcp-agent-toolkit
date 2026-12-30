//! The functions of one file, as the numbers that the comparison needs.

use super::tokens::{assigned_name, grammar, name_of, tokens, Token};
use super::Options;
use std::collections::HashMap;
use tree_sitter::{Node, Parser};

/// Why a file of another language has no verdict.
pub const NO_PARSER: &str = "no parser for this language in this build";

/// One function of the project.
#[derive(Debug, Clone)]
pub struct Function {
    pub file: String,
    pub name: String,
    pub line: usize,
    pub end_line: usize,
    /// Test code, judged by its path or by a `#[test]` or `#[cfg(test)]` around it.
    pub test: bool,
    pub tokens: usize,
    /// The same for two functions that differ at most in comments and layout.
    pub exact: u64,
    /// The same for two functions that also differ in names and values.
    pub renamed: u64,
    pub(super) shingles: Vec<u64>,
    /// The line range of the function around this one, if it is a nested one.
    pub(super) outer: Option<(usize, usize)>,
}

impl Function {
    #[must_use]
    pub fn lines(&self) -> usize {
        self.end_line + 1 - self.line
    }

    /// Whether this one is a part of `other`, or the same one.
    pub(super) fn is_inside(&self, other: &Self) -> bool {
        self.file == other.file && self.line >= other.line && self.end_line <= other.end_line
    }
}

/// FNV-1a. A baseline stores these numbers, so they must never depend on the
/// Rust version, as the numbers of `DefaultHasher` may.
pub(super) fn hash<'a>(parts: impl IntoIterator<Item = &'a str>) -> u64 {
    let mut sum = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for byte in part.bytes().chain([0]) {
            sum = (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    sum
}

fn is_test_attribute(text: &str) -> bool {
    let text: String = text.split_whitespace().collect();
    ["#[test", "#[cfg(test", "#[cfg(all(test", "#[rstest"]
        .iter()
        .any(|start| text.starts_with(start))
        || text.contains("::test]")
        || text.contains("::test(")
}

fn is_test_path(file: &str) -> bool {
    let mut parts = file.rsplit('/');
    let name = parts.next().unwrap_or(file);
    let stem = name.split('.').next().unwrap_or(name);
    stem.starts_with("test_")
        || stem == "tests"
        || ["_test", "_tests", "_spec"]
            .iter()
            .any(|end| stem.ends_with(end))
        || stem.contains("_tests_")
        || name.contains(".test.")
        || name.contains(".spec.")
        || parts.any(|dir| matches!(dir, "tests" | "test" | "__tests__" | "spec" | "fixtures"))
}

/// The functions of one file, and why the file has no complete verdict.
pub(super) fn read_file(
    file: &str,
    source: &str,
    options: &Options,
) -> (Vec<Function>, Option<&'static str>) {
    let ending = file.rsplit('.').next().unwrap_or_default();
    if ending == "lean" {
        return super::read_lean::read_lean_file(file, source, options);
    }
    let Some((language, kinds)) = grammar(ending) else {
        return (Vec::new(), Some(NO_PARSER));
    };
    let mut parser = Parser::new();
    let tree = parser.set_language(&language).ok();
    let Some(tree) = tree.and_then(|()| parser.parse(source, None)) else {
        return (Vec::new(), Some("does not parse"));
    };
    let mut found = Vec::new();
    let mut open = vec![(tree.root_node(), is_test_path(file), None)];
    while let Some((node, test, outer)) = open.pop() {
        let mut around = outer;
        if kinds.contains(&node.kind()) {
            let place = (node.start_position().row + 1, node.end_position().row + 1);
            if !node.has_error() {
                found.extend(
                    read_function(file, source, node, place, test, outer).filter(|f| {
                        f.lines() >= options.min_lines
                            && f.tokens >= options.min_tokens
                            && options.max_tokens.is_none_or(|most| f.tokens <= most)
                    }),
                );
            }
            around = Some(place);
        }
        let children = children(node, source, test);
        open.extend(
            children
                .into_iter()
                .map(|(child, test)| (child, test, around)),
        );
    }
    let note = tree
        .root_node()
        .has_error()
        .then_some("does not parse completely");
    (found, note)
}

/// What stands in `node`, and whether it is test code.
fn children<'t>(node: Node<'t>, source: &str, test: bool) -> Vec<(Node<'t>, bool)> {
    let (mut marked, mut inside) = (false, test);
    let mut found = Vec::new();
    for child in (0..node.child_count() as u32).filter_map(|i| node.child(i)) {
        let text = &source[child.byte_range()];
        match child.kind() {
            "inner_attribute_item" => inside |= is_test_attribute(&text.replacen("#!", "#", 1)),
            "attribute_item" => marked |= is_test_attribute(text),
            kind if kind.contains("comment") => {}
            _ => {
                found.push((child, inside || marked));
                marked = false;
            }
        }
    }
    found
}

fn read_function(
    file: &str,
    source: &str,
    node: Node<'_>,
    (line, end_line): (usize, usize),
    test: bool,
    outer: Option<(usize, usize)>,
) -> Option<Function> {
    node.child_by_field_name("body")?;
    let own = name_of(node);
    let tokens = tokens(node, source, own);
    let mut numbers: HashMap<&str, String> = HashMap::new();
    let mut renamed = Vec::with_capacity(tokens.len());
    let mut loose = Vec::with_capacity(tokens.len());
    for token in &tokens {
        let next = numbers.len();
        let (exactly, roughly) = match token {
            Token::Fixed(text) => ((*text).to_string(), *text),
            Token::Value(sort, _) => ((*sort).to_string(), *sort),
            Token::Name(text) => {
                let number = numbers.entry(text).or_insert_with(|| format!("${next}"));
                (number.clone(), "$")
            }
        };
        renamed.push(exactly);
        loose.push(roughly);
    }
    let mut shingles: Vec<u64> = loose
        .windows(5)
        .map(|run| hash(run.iter().copied()))
        .collect();
    shingles.sort_unstable();
    shingles.dedup();
    let name = own.or_else(|| assigned_name(node));
    Some(Function {
        file: file.to_string(),
        name: name
            .map_or("(no name)", |n| &source[n.byte_range()])
            .to_string(),
        line,
        end_line,
        test,
        tokens: tokens.len(),
        exact: hash(
            tokens
                .iter()
                .map(|t| t.text())
                .chain(own.map(|n| &source[n.byte_range()])),
        ),
        renamed: hash(renamed.iter().map(String::as_str)),
        shingles,
        outer,
    })
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
