//! What the line readers of several languages have in common.

#[cfg(any(feature = "csharp-ast", feature = "java-ast"))]
use crate::services::context::AstItem;

/// As many closing braces as opening ones, and no `!!!`.
pub(super) fn is_plausible(source: &str) -> bool {
    let open_braces = source.chars().filter(|&c| c == '{').count();
    let close_braces = source.chars().filter(|&c| c == '}').count();
    open_braces == close_braces && !source.contains("!!!")
}

/// The word behind `keyword`, without an opening brace that touches it.
#[cfg(any(feature = "csharp-ast", feature = "java-ast", feature = "kotlin-ast"))]
pub(super) fn name_after(line: &str, keyword: &str) -> Option<String> {
    let mut words = line.split_whitespace().skip_while(|word| *word != keyword);
    let name = words.nth(1)?;
    Some(name.trim_end_matches('{').to_string())
}

/// The visibility that a line states, or the one its language takes for granted.
#[cfg(any(feature = "csharp-ast", feature = "java-ast", feature = "kotlin-ast"))]
pub(super) fn visibility(line: &str, unstated: &str) -> String {
    ["public", "private", "protected"]
        .into_iter()
        .find(|word| line.contains(word))
        .unwrap_or(unstated)
        .to_string()
}

/// How many lines in the body of a class are members.
#[cfg(any(feature = "csharp-ast", feature = "java-ast"))]
pub(super) fn members_of(source: &str, class: &str, is_member: fn(&str) -> bool) -> usize {
    let declaration = format!("class {class}");
    let lines = source.lines().map(str::trim);
    let mut lines = lines.skip_while(|line| !line.contains(&declaration));
    let mut depth = i32::from(lines.next().is_some_and(|line| line.contains('{')));
    let body = lines.take_while(|line| {
        depth += crate::utils::words::brace_balance(line);
        depth > 0
    });
    body.filter(|line| is_member(line)).count()
}

#[cfg(any(feature = "csharp-ast", feature = "java-ast"))]
pub(super) fn has_parentheses(line: &str) -> bool {
    line.contains('(') && line.contains(')')
}

#[cfg(any(feature = "csharp-ast", feature = "java-ast"))]
pub(super) fn has_visibility(line: &str) -> bool {
    ["public", "private", "protected"]
        .iter()
        .any(|word| line.contains(word))
}

/// The first name with a `(` right behind it and a word before it.
#[cfg(any(feature = "csharp-ast", feature = "java-ast"))]
pub(super) fn name_before_parenthesis(line: &str) -> Option<String> {
    let is_name =
        |name: &&str| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    let words = line.split_whitespace().skip(1);
    let names = words
        .filter_map(|word| word.split_once('('))
        .map(|(name, _)| name);
    names.into_iter().find(is_name).map(str::to_string)
}

/// Cyclomatic and cognitive complexity: one, and what each line adds.
#[cfg(any(feature = "csharp-ast", feature = "kotlin-ast"))]
pub(super) fn complexity(source: &str, of_line: fn(&str) -> (u32, u32)) -> (u32, u32) {
    source.lines().map(str::trim).map(of_line).fold(
        (1, 1),
        |(cyclomatic, cognitive), (more_cyclomatic, more_cognitive)| {
            (cyclomatic + more_cyclomatic, cognitive + more_cognitive)
        },
    )
}

/// What one line adds: a branch counts twice, an operator only for the cyclomatic part.
#[cfg(any(feature = "csharp-ast", feature = "kotlin-ast"))]
pub(super) fn complexity_of_line(line: &str, loops: &[&str], branches: &[&str]) -> (u32, u32) {
    let has = |words: &[&str]| u32::from(words.iter().any(|word| line.contains(word)));
    let nested = has(loops) + has(branches);
    (nested + has(&["&&", "||"]), nested)
}

/// How C# and Java write down a type.
#[cfg(any(feature = "csharp-ast", feature = "java-ast"))]
pub(super) struct Declarations<'a> {
    pub name_of: fn(&str) -> Option<String>,
    /// The visibility of a type that is not `public`.
    pub otherwise: &'a str,
    /// The package or namespace, or nothing.
    pub package: &'a str,
}

#[cfg(any(feature = "csharp-ast", feature = "java-ast"))]
impl Declarations<'_> {
    /// Name, qualified name and visibility of each type.
    fn found<'s>(&'s self, source: &'s str) -> impl Iterator<Item = (String, String, String)> + 's {
        source.lines().map(str::trim).filter_map(move |line| {
            let name = (self.name_of)(line)?;
            let visibility = if line.contains("public") {
                "public"
            } else {
                self.otherwise
            };
            let qualified = if self.package.is_empty() {
                name.clone()
            } else {
                format!("{}::{name}", self.package)
            };
            Some((name, qualified, visibility.to_string()))
        })
    }

    pub(crate) fn classes(&self, source: &str, members: &dyn Fn(&str) -> usize) -> Vec<AstItem> {
        self.found(source)
            .map(|(class, name, visibility)| AstItem::Struct {
                name,
                visibility,
                fields_count: members(&class),
                derives: vec![],
                line: 1,
            })
            .collect()
    }

    pub(crate) fn interfaces(&self, source: &str) -> Vec<AstItem> {
        self.found(source)
            .map(|(_, name, visibility)| AstItem::Trait {
                name,
                visibility,
                line: 1,
            })
            .collect()
    }
}

#[cfg(all(test, feature = "java-ast", feature = "kotlin-ast"))]
mod tests {
    use super::*;

    #[test]
    fn members_are_counted_in_the_body_of_their_class_only() {
        let source = "class A {\n void a()\n if (x) {\n b()\n }\n}\nclass B {\n c()\n}\n";
        assert_eq!(members_of(source, "A", has_parentheses), 3);
        assert_eq!(members_of(source, "B", has_parentheses), 1);
        assert_eq!(members_of(source, "C", has_parentheses), 0);
    }

    #[test]
    fn a_method_has_a_word_before_its_name() {
        let name = |line| name_before_parenthesis(line).unwrap_or_default();
        assert_eq!(name("public void run(int a)"), "run");
        assert_eq!(name("run(int a)"), "");
        assert_eq!(name("int x = (a) + b(1)"), "b");
    }

    #[test]
    fn a_name_is_the_word_behind_the_keyword() {
        assert_eq!(
            name_after("public class Cart{", "class"),
            Some("Cart".into())
        );
        assert_eq!(
            name_after("interface Shop {", "interface"),
            Some("Shop".into())
        );
        assert_eq!(name_after("val subclass = 1", "class"), None);
        assert_eq!(name_after("sealed class", "class"), None);
    }

    #[test]
    fn a_line_without_a_modifier_has_the_visibility_of_its_language() {
        assert_eq!(visibility("private void run()", "package"), "private");
        assert_eq!(visibility("protected void run()", "package"), "protected");
        assert_eq!(visibility("void run()", "package"), "package");
    }
}
