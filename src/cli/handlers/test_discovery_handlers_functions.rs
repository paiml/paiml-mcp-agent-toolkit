/// A function with an attribute that makes it a test.
#[derive(Debug, Clone, PartialEq)]
struct TestFunction {
    /// Its name behind the modules it is in, as in `tests::works`
    path: String,
    /// The first byte of the function, behind its attributes
    start: usize,
    is_ignored: bool,
}

impl TestFunction {
    fn name(&self) -> &str {
        self.path.rsplit("::").next().unwrap_or_default()
    }
}

/// The words of a Rust file with the place of each, without comments and literals.
#[cfg(feature = "rust-ast")]
fn words(source: &str) -> Vec<(usize, &str)> {
    fn add<'a>(node: tree_sitter::Node, source: &'a str, found: &mut Vec<(usize, &'a str)>) {
        if node.kind().ends_with("_literal") || node.kind().ends_with("_comment") {
            return;
        }
        if node.child_count() == 0 {
            found.push((node.start_byte(), &source[node.byte_range()]));
        }
        for child in node.children(&mut node.walk()) {
            add(child, source, found);
        }
    }
    let mut parser = tree_sitter::Parser::new();
    let mut found = Vec::new();
    let language = tree_sitter_rust::LANGUAGE.into();
    let tree = parser.set_language(&language).ok();
    if let Some(tree) = tree.and_then(|()| parser.parse(source, None)) {
        add(tree.root_node(), source, &mut found);
    }
    found
}

/// Without the parser no test is found, and the commands say so.
#[cfg(not(feature = "rust-ast"))]
fn words(_source: &str) -> Vec<(usize, &str)> {
    Vec::new()
}

/// The tests of a Rust file. It is read word by word, because a macro like `proptest! { … }`
/// has functions with tests that are no items for a parser.
fn test_functions(source: &str) -> Vec<TestFunction> {
    let words = words(source);
    let word = |at: usize| words.get(at).map_or("", |(_, word)| *word);
    let (mut found, mut attributes, mut first_word) = (Vec::new(), Vec::new(), None);
    // The braces that are open, each with its name when it is a module
    let mut open: Vec<Option<&str>> = Vec::new();
    let mut at = 0;
    while let Some(&(start, text)) = words.get(at) {
        at += 1;
        match text {
            "#" if word(at) == "[" => {
                let (from, mut depth) = (words[at].0, 1);
                while depth > 0 && at + 1 < words.len() {
                    at += 1;
                    depth += i32::from(word(at) == "[") - i32::from(word(at) == "]");
                }
                attributes.push(&source[from..words[at].0]);
                at += 1;
                continue;
            }
            "pub" | "async" | "unsafe" | "const" | "extern" => {
                first_word.get_or_insert(start);
                continue;
            }
            "(" | "crate" | "super" | ")" if first_word.is_some() => continue,
            "fn" if attributes
                .iter()
                .any(|attribute| is_test_attribute(attribute)) =>
            {
                let modules = open.iter().flatten().copied();
                found.push(TestFunction {
                    path: modules.chain([word(at)]).collect::<Vec<_>>().join("::"),
                    start: first_word.unwrap_or(start),
                    is_ignored: attributes.iter().any(|a| attribute_path(a) == "ignore"),
                });
            }
            "{" => open.push((at > 2 && word(at - 3) == "mod").then(|| word(at - 2))),
            "}" => drop(open.pop()),
            _ => {}
        }
        attributes.clear();
        first_word = None;
    }
    found
}

/// `tokio::test` of `[tokio::test(flavor = "…")]`
fn attribute_path(attribute: &str) -> &str {
    let attribute = attribute.trim_start_matches(|c: char| c == '[' || c.is_whitespace());
    let end = attribute.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'));
    end.map_or(attribute, |end| &attribute[..end])
}

/// `[test]`, `[tokio::test(…)]`, `[rstest]`, `[quickcheck]` and `[cfg_attr(…, test)]`, but not
/// `[cfg(test)]`.
fn is_test_attribute(attribute: &str) -> bool {
    let path = attribute_path(attribute);
    if path != "cfg_attr" {
        return path.contains("test") || path == "quickcheck";
    }
    // The condition ends at the first comma that is not in brackets of its own.
    let mut depth = 0;
    let after_condition = attribute.find(|c: char| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        c == ',' && depth == 1
    });
    let rest = after_condition.map_or("", |at| &attribute[at + 1..]);
    rest.split(',').any(is_test_attribute)
}
