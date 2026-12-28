//! Reads one Go file into definitions and references.

use super::mentions::is_name;
use super::project::Strings;
use super::{Definition, Kind, Reference, SourceFile, Target};
use tree_sitter::{Node, Parser};

/// The beginnings of the names that `go test` runs.
const TESTS: &[&str] = &["Test", "Benchmark", "Fuzz", "Example"];

/// Comments that offer the function below them to code outside of Go.
const EXPORTS: &[&str] = &["//export ", "//go:linkname ", "//go:wasmexport "];

/// Comments that tell a tool to read the type or function below them.
const MARKS: &[&str] = &[
    "swagger:",
    "+k8s",
    "+genclient",
    "+kubebuilder",
    "@Router",
    "@Summary",
];

/// Fill `file` from `source`. The caller has set the path, the module and `is_test`.
pub(super) fn read(source: &str, file: &mut SourceFile) -> Option<Strings> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_go::LANGUAGE.into()).ok()?;
    let tree = parser.parse(source, None)?;
    let root = tree.root_node();
    let mut reader = Reader {
        source,
        file,
        strings: Strings {
            broken: root.has_error(),
            ..Strings::default()
        },
        open: vec![(root, None)],
    };
    // A loop with its own stack: an expression can nest deeper than the stack of a thread.
    while let Some((node, by)) = reader.open.pop() {
        reader.visit(node, by);
    }
    let strings = reader.strings;
    file.hides_names = true;
    file.sealed = !strings.broken && !source.contains("import \"C\"");
    Some(strings)
}

struct Reader<'a, 't> {
    source: &'a str,
    file: &'a mut SourceFile,
    strings: Strings,
    /// The nodes to read, each with the definition around it.
    open: Vec<(Node<'t>, Option<usize>)>,
}

impl<'a, 't> Reader<'a, 't> {
    fn text(&self, node: Node<'_>) -> &'a str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    fn refer(&mut self, to: Target, by: Option<usize>) {
        self.file.references.push(Reference { by, to });
    }

    fn open_all_but(&mut self, node: Node<'t>, left_out: Option<Node<'t>>, by: Option<usize>) {
        let mut cursor = node.walk();
        let parts = node.named_children(&mut cursor);
        let parts = parts.filter(|part| Some(*part) != left_out);
        self.open.extend(parts.map(|part| (part, by)));
    }

    fn visit(&mut self, node: Node<'t>, by: Option<usize>) {
        match node.kind() {
            "function_declaration" => self.define(node, Kind::Function, by),
            "method_declaration" => self.define(node, Kind::Method, by),
            "type_spec" | "type_alias" => self.define(node, Kind::Class, by),
            _ => self.visit_name(node, by),
        }
    }

    fn visit_name(&mut self, node: Node<'t>, by: Option<usize>) {
        match node.kind() {
            "identifier" | "type_identifier" => {
                self.refer(Target::Name(self.text(node).to_string()), by);
            }
            "field_identifier" => self.refer(Target::Member(self.text(node).to_string()), by),
            "qualified_type" => {
                if let Some(name) = node.child_by_field_name("name") {
                    self.refer(Target::Member(self.text(name).to_string()), by);
                }
            }
            _ => self.visit_binding(node, by),
        }
    }

    /// A parameter gives a new name. It uses none.
    fn visit_binding(&mut self, node: Node<'t>, by: Option<usize>) {
        match node.kind() {
            "parameter_declaration" | "variadic_parameter_declaration" => {
                let kind = node.child_by_field_name("type");
                self.open.extend(kind.map(|kind| (kind, by)));
            }
            "field_declaration" => self.field(node, by),
            _ => self.visit_text(node, by),
        }
    }

    fn visit_text(&mut self, node: Node<'t>, by: Option<usize>) {
        match node.kind() {
            "import_spec" => self.import(node),
            "package_clause" => {}
            "interpreted_string_literal" | "raw_string_literal" => self.string(node),
            "comment" => self.comment(node),
            _ => self.open_all_but(node, None, by),
        }
    }

    /// A field gives a new name too, unless it embeds a type.
    fn field(&mut self, node: Node<'t>, by: Option<usize>) {
        for part in ["type", "tag"] {
            let part = node.child_by_field_name(part);
            self.open.extend(part.map(|part| (part, by)));
        }
    }

    fn define(&mut self, node: Node<'t>, kind: Kind, by: Option<usize>) {
        let name_node = node.child_by_field_name("name");
        let Some(name) = name_node.map(|name| self.text(name)) else {
            return self.open_all_but(node, None, by);
        };
        if name == "_" {
            return self.open_all_but(node, name_node, by);
        }
        let index = self.file.definitions.len();
        let public = name.starts_with(char::is_uppercase);
        let is_run = match kind {
            Kind::Function if self.file.is_test => TESTS.iter().any(|t| name.starts_with(t)),
            _ => false,
        };
        // Go asks no type to say which interfaces it has.
        let hook = (kind == Kind::Method && public)
            .then(|| "an interface of another package may ask for it".to_string());
        self.file.definitions.push(Definition {
            kind,
            name: name.to_string(),
            line: node.start_position().row + 1,
            end_line: node.end_position().row + 1,
            parent: by,
            bases: Vec::new(),
            public,
            hook: hook.or_else(|| self.mark_above(node)),
            implicit: is_run || kind == Kind::Function && matches!(name, "main" | "init"),
            picks_methods: None,
            unwritten: false,
        });
        self.open_all_but(node, name_node, Some(index));
    }

    fn mark_above(&self, node: Node<'t>) -> Option<String> {
        let whole = match node.kind() {
            "type_spec" | "type_alias" => node.parent()?,
            _ => node,
        };
        let above = |node: &Node<'t>| node.prev_named_sibling();
        let comments = std::iter::successors(above(&whole), above);
        let mut comments = comments.take_while(|node| node.kind() == "comment");
        let mark = comments.find_map(|node| {
            let text = self.text(node);
            MARKS.iter().find(|mark| text.contains(*mark))
        })?;
        Some(format!("a tool reads its comment `{mark}`"))
    }

    /// `import . "package"` brings all its names into the file.
    fn import(&mut self, node: Node<'t>) {
        let name = node.child_by_field_name("name");
        self.file.star_import |= name.is_some_and(|name| name.kind() == "dot");
    }

    fn string(&mut self, node: Node<'t>) {
        let line = node.start_position().row + 1;
        let text = self.text(node).trim_matches(['"', '`']);
        if text.split('.').all(is_name) {
            let names = text.split('.').map(|name| (name.to_string(), line));
            self.strings.names.extend(names);
        } else if text.contains(|c: char| c.is_whitespace() || c == '(') {
            self.strings.texts.push((text.to_string(), line));
        }
    }

    fn comment(&mut self, node: Node<'t>) {
        let text = self.text(node);
        let export = EXPORTS.iter().find_map(|start| text.strip_prefix(start));
        let name = export.and_then(|rest| rest.split_whitespace().next());
        if let Some(name) = name {
            self.refer(Target::Name(name.to_string()), None);
        }
    }
}
