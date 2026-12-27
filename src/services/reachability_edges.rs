//! What one `.rs` file declares: the modules it loads, the files it includes as code, and the
//! files it includes as text.
//!
//! It reads the file with strings and comments blanked out, so a `mod x;` in a test fixture or in
//! a comment is no declaration. Too much reachability is the dangerous direction: it hides the
//! files that [`super::reachability`] looks for.

use super::reachability::QUARANTINE_FEATURE;
use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
use std::path::{Path, PathBuf};

/// One declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edge {
    pub target: Target,
    /// The inline modules around it, outermost first.
    pub inside: Vec<String>,
    /// It is behind [`QUARANTINE_FEATURE`], so no build that anybody runs follows it.
    pub quarantined: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// `mod name;`
    Module(String),
    /// `#[path = "file"] mod name;`
    ModuleAt(String),
    /// `include!("file")`
    Code(String),
    /// `include_str!("file")` and `include_bytes!("file")`
    Text(String),
}

impl Edge {
    /// The file it names. `owns_folder` is true for a crate root and for a file loaded with
    /// `#[path]`: their modules lie beside them, as for `mod.rs`. The modules of any other
    /// `foo.rs` lie in `foo/`.
    pub(super) fn resolve(&self, owner: &Path, owns_folder: bool) -> Option<PathBuf> {
        let folder = owner.parent()?;
        let owns_folder = owns_folder || owner.file_name()? == "mod.rs";
        let mut modules = folder.to_path_buf();
        if !owns_folder {
            modules.push(owner.file_stem()?);
        }
        modules.extend(&self.inside);
        let candidates = match &self.target {
            Target::Module(name) => vec![
                modules.join(format!("{name}.rs")),
                modules.join(name).join("mod.rs"),
            ],
            Target::ModuleAt(file) if !self.inside.is_empty() => vec![modules.join(file)],
            Target::ModuleAt(file) | Target::Code(file) | Target::Text(file) => {
                vec![folder.join(file)]
            }
        };
        candidates.into_iter().find(|file| file.is_file())
    }

    /// The name in `mod name;`, for the message that its file is missing.
    pub(super) fn missing_module(&self) -> Option<&str> {
        match &self.target {
            Target::Module(name) => Some(name),
            _ => None,
        }
    }
}

/// The `.rs` paths that stand in string literals. A test opens its input this way.
pub(crate) fn paths_in_literals(source: &str) -> Vec<&str> {
    let is_path =
        |s: &&str| s.ends_with(".rs") && s.contains('/') && !s.contains(char::is_whitespace);
    let code = source.lines().filter(|l| !l.trim_start().starts_with("//"));
    code.flat_map(|line| line.split('"').skip(1).step_by(2))
        .filter(is_path)
        .collect()
}

/// Every declaration in a source file.
pub(crate) fn of(source: &str) -> Vec<Edge> {
    let code = mask_non_code(source, CommentSyntax::Rust);
    let mut reader = Reader {
        source,
        code: &code,
        at: 0,
        attributes: Vec::new(),
        inside: Vec::new(),
        depth: 0,
        edges: Vec::new(),
    };
    while reader.at < code.len() {
        reader.step();
    }
    reader.edges
}

struct Reader<'a> {
    source: &'a str,
    /// `source` with blanks for strings and comments, byte by byte.
    code: &'a [u8],
    at: usize,
    /// The attributes of the item that comes next.
    attributes: Vec<&'a str>,
    /// The open inline modules, each with the depth of braces before it.
    inside: Vec<(String, usize)>,
    depth: usize,
    edges: Vec<Edge>,
}

impl<'a> Reader<'a> {
    fn step(&mut self) {
        match self.code[self.at] {
            b'#' if self.code.get(self.at + 1) == Some(&b'[') => {
                let start = self.at;
                self.at = self.end_of_group(start + 1);
                self.attributes.extend(self.source.get(start..self.at));
            }
            b'{' => self.end_item(self.depth + 1),
            b'}' => self.end_item(self.depth.saturating_sub(1)),
            b';' => self.end_item(self.depth),
            b if is_word(b) => self.word(),
            _ => self.at += 1,
        }
    }

    /// An attribute belongs to one item only.
    fn end_item(&mut self, depth: usize) {
        self.depth = depth;
        self.inside.retain(|(_, before)| *before < depth);
        self.attributes.clear();
        self.at += 1;
    }

    fn word(&mut self) {
        match self.take_word() {
            "mod" => self.module(),
            "include" => self.include(Target::Code),
            "include_str" | "include_bytes" => self.include(Target::Text),
            _ => {}
        }
    }

    fn module(&mut self) {
        self.skip_space();
        let name = self.take_word().to_string();
        self.skip_space();
        match self.code.get(self.at) {
            Some(b'{') if !name.is_empty() => self.inside.push((name, self.depth)),
            Some(b';') if !name.is_empty() => {
                let path = self.attributes.iter().find(|a| a.starts_with("#[path"));
                let target = match path.and_then(|a| first_literal(a)) {
                    Some(file) => Target::ModuleAt(file.to_string()),
                    None => Target::Module(name),
                };
                self.push(target);
            }
            _ => {}
        }
    }

    fn include(&mut self, target: fn(String) -> Target) {
        self.skip_space();
        if self.code.get(self.at) != Some(&b'!') {
            return;
        }
        self.at += 1;
        self.skip_space();
        let start = self.at;
        self.at = self.end_of_group(start);
        let arguments = self.source.get(start..self.at).unwrap_or_default();
        let Some(file) = first_literal(arguments) else {
            return;
        };
        // `include_str!(concat!("folder/", $name))` in a macro: the names are other literals of
        // the same file.
        if file.ends_with('/') && arguments.contains("concat!") {
            let names = self.source.split('"').filter(|name| name.ends_with(".rs"));
            for name in names.collect::<Vec<_>>() {
                self.push(target(format!("{file}{name}")));
            }
        } else {
            self.push(target(file.to_string()));
        }
    }

    fn push(&mut self, target: Target) {
        let quarantined = |a: &&str| a.starts_with("#[cfg(") && a.contains(QUARANTINE_FEATURE);
        self.edges.push(Edge {
            target,
            inside: self.inside.iter().map(|(name, _)| name.clone()).collect(),
            quarantined: self.attributes.iter().any(quarantined),
        });
    }

    fn take_word(&mut self) -> &'a str {
        let start = self.at;
        let rest = self.code[start..].iter();
        self.at += rest.take_while(|&&b| is_word(b)).count();
        self.source.get(start..self.at).unwrap_or_default()
    }

    fn skip_space(&mut self) {
        let rest = self.code[self.at..].iter();
        self.at += rest.take_while(|b| b.is_ascii_whitespace()).count();
    }

    /// Just past the bracket that closes the one at `open`.
    fn end_of_group(&self, open: usize) -> usize {
        let mut depth = 0usize;
        for (i, b) in self.code.iter().enumerate().skip(open) {
            match b {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                return i + 1;
            }
        }
        self.code.len()
    }
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || !b.is_ascii()
}

/// The text between the first two quotes.
fn first_literal(text: &str) -> Option<&str> {
    text.split('"').nth(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(source: &str) -> Vec<Target> {
        of(source).into_iter().map(|e| e.target).collect()
    }

    fn module(name: &str) -> Target {
        Target::Module(name.to_string())
    }

    #[test]
    fn strings_and_comments_declare_nothing() {
        let source = "mod a; // mod b;\n/* mod c; */\n\
            const F: &str = r#\"\nmod d;\n#[path = \"x.rs\"] mod e;\n\"#;\n\
            const G: &str = \"\nmod f;\n\";\npub(crate) mod g;\n";
        assert_eq!(targets(source), [module("a"), module("g")]);
    }

    #[test]
    fn a_declaration_may_share_its_line_and_its_attributes_may_go_on_over_lines() {
        let source = "#[cfg(test)] mod a;\n#[path =\n  \"b.rs\"]\nmod b; mod c;\n";
        let b = Target::ModuleAt("b.rs".to_string());
        assert_eq!(targets(source), [module("a"), b, module("c")]);
        let cfg =
            format!("#[cfg(all(\n    test,\n    {QUARANTINE_FEATURE}\n))]\nmod q;\nmod live;");
        let quarantined: Vec<bool> = of(&cfg).iter().map(|e| e.quarantined).collect();
        assert_eq!(quarantined, [true, false]);
    }

    /// `#[cfg(…)]` on a function must not mark a module further down, nor the reverse.
    #[test]
    fn an_attribute_belongs_to_the_next_item_only() {
        let source = format!("#[cfg({QUARANTINE_FEATURE})]\nfn helper() {{}}\npub mod later;\n");
        let edges = of(&source);
        assert_eq!(edges.len(), 1);
        assert!(!edges[0].quarantined);
    }

    #[test]
    fn a_module_in_an_inline_module_lies_in_its_folder() {
        let edges = of("mod outer { fn f() { if x {} } mod inner { mod deep; } mod b; }\nmod c;");
        let inside: Vec<String> = edges.iter().map(|e| e.inside.join("/")).collect();
        assert_eq!(inside, ["outer/inner", "outer", ""]);
    }

    #[test]
    fn a_path_in_a_literal_is_found_and_one_in_a_comment_is_not() {
        let source =
            "/// See \"tests/doc.rs\".\nopen(\"tests/data/a.rs\", \"b.rs\", \"no x/y.rs\");";
        assert_eq!(paths_in_literals(source), ["tests/data/a.rs"]);
    }

    #[test]
    fn text_is_included_directly_or_through_a_macro() {
        let source =
            "const A: &str = include_str!(\"a.rs\");\nmacro_rules! f { ($p:literal) => {\n\
            include_str!(concat!(\"data/\", $p)) } }\nf!(\"one.rs\");\ninclude!(\"b.rs\");";
        let text = |file: &str| Target::Text(file.to_string());
        let found = targets(source);
        assert!(found.contains(&text("a.rs")) && found.contains(&text("data/one.rs")));
        assert!(found.contains(&Target::Code("b.rs".to_string())));
        assert!(!found.contains(&text("b.rs")));
    }
}
