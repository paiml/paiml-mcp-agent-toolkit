#![cfg_attr(coverage_nightly, coverage(off))]
//! What the line-by-line scanners for Java, C# and Kotlin have in common. They read lines, not a syntax tree.

use crate::services::context::AstItem;

/// One declaration per line that `item_of` recognises, in the order of the file.
pub(super) fn items_of_lines<'a>(
    source: &'a str,
    item_of: impl Fn(&'a str) -> Option<AstItem> + 'a,
) -> impl Iterator<Item = AstItem> + 'a {
    source.lines().filter_map(move |line| item_of(line.trim()))
}

/// Blank text is `None`: nothing to scan. Text with unequal braces, or with the marks of broken input, is an error.
pub(super) fn scannable(source: &str, language: &str) -> Result<Option<()>, String> {
    if source.trim().is_empty() {
        return Ok(None);
    }
    let count = |brace: char| source.chars().filter(|&c| c == brace).count();
    if source.contains("!!!") || count('{') != count('}') {
        return Err(format!("Invalid {language} syntax"));
    }
    Ok(Some(()))
}

/// The word after `keyword`, as it stands in the line.
pub(super) fn word_after<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let mut words = line.split_whitespace();
    words.find(|word| *word == keyword)?;
    words.next()
}

/// `package::name`, or just the name where the file has no package.
pub(super) fn qualified(package: &str, name: &str) -> String {
    if package.is_empty() {
        name.to_string()
    } else {
        format!("{package}::{name}")
    }
}

/// The visibility a line names, else the language's `default`.
pub(super) fn visibility(line: &str, default: &str) -> String {
    ["public", "private", "protected"]
        .into_iter()
        .find(|word| line.contains(word))
        .unwrap_or(default)
        .to_string()
}

/// `public` where the line says so, else the language's `default`.
pub(super) fn public_or(line: &str, default: &str) -> String {
    let public = line.contains("public");
    if public { "public" } else { default }.to_string()
}

/// How many lines in the body of `class` are members.
#[provable_contracts_macros::contract("counting-v1.yaml", equation = "matching_at_most_all")]
pub(super) fn count_members(source: &str, class: &str, is_member: impl Fn(&str) -> bool) -> usize {
    let head = format!("class {class}");
    let mut depth: Option<i64> = None;
    let mut members = 0;
    for line in source.lines().map(str::trim) {
        if line.contains(&head) {
            depth = Some(depth.unwrap_or(0) + i64::from(line.contains('{')));
        } else if let Some(open) = depth.as_mut() {
            *open += line.matches('{').count() as i64 - line.matches('}').count() as i64;
            if *open <= 0 {
                break;
            }
            members += usize::from(is_member(line));
        }
    }
    members
}

/// Cyclomatic and cognitive complexity: both start at 1. A line with a branch and a line with a case add 1 to each,
/// a line with `&&` or `||` adds 1 to the first.
#[provable_contracts_macros::contract("counting-v1.yaml", equation = "cognitive_at_most_cyclomatic")]
pub(super) fn complexity(source: &str, branches: &[&str], cases: &[&str]) -> (u32, u32) {
    let (mut cyclomatic, mut cognitive) = (1, 1);
    for line in source.lines() {
        let has = |marks: &[&str]| u32::from(marks.iter().any(|mark| line.trim().contains(mark)));
        let shared = has(branches) + has(cases);
        cyclomatic += shared + has(&["&&", "||"]);
        cognitive += shared;
    }
    (cyclomatic, cognitive)
}

/// The name in front of the first `(` that follows a type: `int size()` gives `size`.
pub(super) fn method_name(line: &str) -> Option<&str> {
    let names = line.split_whitespace().skip(1);
    names
        .filter_map(|word| word.split_once('('))
        .map(|(name, _)| name)
        .find(|name| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_members_in_the_body_count() {
        let source = "class A {\n int x;\n void a() {\n }\n void b() {}\n}\nvoid c() {}\n";
        assert_eq!(count_members(source, "A", |line| line.contains('(')), 2);
        assert_eq!(count_members(source, "B", |_| true), 0);
    }

    #[test]
    fn branches_count_twice_and_logic_once() {
        let source = "if (a && b) {\ncase 1:\nx = 2;\n}";
        assert_eq!(complexity(source, &["if "], &["case "]), (4, 3));
        assert_eq!(complexity("", &["if "], &["case "]), (1, 1));
    }

    #[test]
    fn unequal_braces_and_broken_input_are_refused() {
        assert_eq!(scannable(" \n", "Java"), Ok(None));
        assert_eq!(scannable("class A {}", "Java"), Ok(Some(())));
        for broken in ["class A {", "}", "{} !!!"] {
            assert_eq!(scannable(broken, "Java"), Err("Invalid Java syntax".to_string()));
        }
    }

    #[test]
    fn a_name_needs_its_keyword_and_a_method_its_type() {
        assert_eq!(word_after("public class A{", "class"), Some("A{"));
        assert_eq!(word_after("a class", "class"), None);
        assert_eq!(method_name("int size()"), Some("size"));
        assert_eq!(method_name("size()"), None);
        assert_eq!(method_name("return (a) + b(c)"), Some("b"));
        assert_eq!(visibility("private int x()", "package"), "private");
        assert_eq!(visibility("int x()", "package"), "package");
    }
}
