//! Reads one JavaScript or TypeScript file into definitions and references.

use super::mentions::{is_name, line_with, words};
use super::project::Strings;
use super::{Base, Definition, Import, Kind, Reference, SourceFile, Target};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use tree_sitter::{Node, Parser};

/// Methods that the language, or a library that gets an object without a base class, calls.
const HOOKS: &[&str] = &[
    "apply",
    "catch",
    "destroy",
    "dispose",
    "finally",
    "handleEvent",
    "inspect",
    "next",
    "render",
    "return",
    "then",
    "throw",
    "toJSON",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// Exported names that a framework asks a file for.
const FRAMEWORK_EXPORTS: &[&str] = &[
    "DELETE",
    "ErrorBoundary",
    "GET",
    "HEAD",
    "HydrateFallback",
    "OPTIONS",
    "PATCH",
    "POST",
    "PUT",
    "action",
    "actions",
    "activate",
    "clientAction",
    "clientLoader",
    "deactivate",
    "down",
    "generateImageMetadata",
    "generateMetadata",
    "generateSitemaps",
    "generateStaticParams",
    "generateViewport",
    "getInitialProps",
    "getServerSideProps",
    "getStaticPaths",
    "getStaticProps",
    "handle",
    "handler",
    "headers",
    "links",
    "load",
    "loader",
    "meta",
    "middleware",
    "proxy",
    "register",
    "setup",
    "shouldRevalidate",
    "teardown",
    "up",
];

/// Ways to load files whose names the program only knows while it runs.
const LOADERS: &[&str] = &[
    "import.meta.glob",
    "require.context",
    "require(path",
    "import(path",
    "readdirSync(",
    "readdir(",
    "globSync(",
    "importAll",
];

/// Ways to go through the methods of a class.
const CLASS_WALKS: &[&str] = &[
    "getOwnPropertyNames(",
    "getOwnPropertyDescriptors(",
    "getPrototypeOf(",
    "Reflect.ownKeys(",
];

const FUNCTIONS: &[&str] = &[
    "arrow_function",
    "function_expression",
    "generator_function",
    "class",
];

/// Fill `file` from `source`. The caller has set the path, the module and `is_test`.
pub(super) fn read(source: &str, file: &mut SourceFile) -> Option<Strings> {
    let tree = parse(source, &file.path)?;
    let root = tree.root_node();
    let mut reader = Reader {
        source,
        strings: Strings {
            broken: root.has_error(),
            loader: line_with(source, LOADERS),
            walks_class: line_with(source, CLASS_WALKS),
            ..Strings::default()
        },
        whole_modules: Vec::new(),
        bare: HashMap::new(),
        exported: Vec::new(),
        is_module: false,
        file,
        open: vec![(root, Place::default())],
    };
    // A loop with its own stack: an expression can nest deeper than the stack of a thread.
    while let Some((node, place)) = reader.open.pop() {
        reader.visit(node, place);
    }
    Some(reader.finish())
}

/// JavaScript with types, for Flow, or with an error is read as TypeScript, which allows more.
fn parse(source: &str, path: &Path) -> Option<tree_sitter::Tree> {
    let ending = path.extension()?.to_str()?;
    let mut parser = Parser::new();
    let mut parse = |language: tree_sitter::Language| {
        parser.set_language(&language).ok()?;
        parser.parse(source, None)
    };
    if matches!(ending, "ts" | "mts" | "cts") {
        return parse(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into());
    }
    if ending != "tsx" {
        let tree = parse(tree_sitter_javascript::LANGUAGE.into())?;
        if !tree.root_node().has_error() {
            return Some(tree);
        }
    }
    parse(tree_sitter_typescript::LANGUAGE_TSX.into())
}

#[derive(Debug, Clone, Copy, Default)]
struct Place {
    /// The definition around the node.
    by: Option<usize>,
}

struct Reader<'a, 't> {
    source: &'a str,
    file: &'a mut SourceFile,
    strings: Strings,
    /// `import * as name` and `const name = require(..)`: the name and the module.
    whole_modules: Vec<(String, String)>,
    /// Names that stand alone, not before a dot, with their lines.
    bare: HashMap<&'a str, usize>,
    /// Names inside the file that it exports.
    exported: Vec<String>,
    /// The file imports or exports something, so its names are its own.
    is_module: bool,
    open: Vec<(Node<'t>, Place)>,
}

impl<'a, 't> Reader<'a, 't> {
    fn text(&self, node: Node<'_>) -> &'a str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    fn field(&self, node: Node<'_>, field: &str) -> Option<&'a str> {
        Some(self.text(node.child_by_field_name(field)?))
    }

    fn open_field(&mut self, node: Node<'t>, field: &str, place: Place) {
        if let Some(child) = node.child_by_field_name(field) {
            self.open.push((child, place));
        }
    }

    fn open_children(&mut self, node: Node<'t>, place: Place) {
        self.open
            .extend(children(node).into_iter().map(|child| (child, place)));
    }

    fn open_all_but(&mut self, node: Node<'t>, left_out: Option<Node<'t>>, place: Place) {
        let parts = children(node).into_iter();
        let parts = parts.filter(|child| Some(*child) != left_out);
        self.open.extend(parts.map(|child| (child, place)));
    }

    fn refer(&mut self, to: Target, place: Place) {
        self.file.references.push(Reference { by: place.by, to });
    }

    fn visit(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "function_declaration" | "generator_function_declaration" => {
                self.define(node, node, Kind::Function, place);
            }
            "class_declaration" | "abstract_class_declaration" => {
                self.define(node, node, Kind::Class, place);
            }
            "variable_declarator" => self.variable(node, place),
            _ => self.visit_member_of_a_class(node, place),
        }
    }

    fn visit_member_of_a_class(&mut self, node: Node<'t>, place: Place) {
        let is_field = matches!(node.kind(), "field_definition" | "public_field_definition");
        if !is_field && node.kind() != "method_definition" {
            return self.visit_statement(node, place);
        }
        match (is_field, self.is_in_a_class(place)) {
            (true, true) => self.class_field(node, place),
            (true, false) => self.open_field(node, "value", place),
            (false, true) => self.method(node, node, place),
            (false, false) => self.open_all_but(node, node.child_by_field_name("name"), place),
        }
    }

    fn is_in_a_class(&self, place: Place) -> bool {
        let around = place.by.map(|by| self.file.definitions[by].kind);
        around == Some(Kind::Class)
    }

    fn visit_statement(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "import_statement" => self.import(node),
            "export_statement" => self.export(node, place),
            "abstract_method_signature" => self.mark_unwritten(place),
            "function_signature" | "ambient_declaration" => {}
            _ => self.visit_expression(node, place),
        }
    }

    fn visit_expression(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "call_expression" => self.call(node, place),
            "assignment_expression" => self.assign(node, place),
            "subscript_expression" => self.subscript(node, place),
            "member_expression" | "nested_type_identifier" => self.member(node, place),
            _ => self.visit_text(node, place),
        }
    }

    fn visit_text(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "string" => self.string(node),
            "template_string" => self.template(node, place),
            "comment" => self.comment(node, place),
            _ => self.visit_name(node, place),
        }
    }

    fn visit_name(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "identifier" | "type_identifier" | "shorthand_property_identifier" => {
                self.name(node, place);
            }
            "shorthand_property_identifier_pattern" => {
                self.refer(Target::Member(self.text(node).to_string()), place);
            }
            "pair_pattern" => {
                if let Some(key) = self.field(node, "key") {
                    let key = key.trim_matches(['"', '\'']).to_string();
                    self.refer(Target::Member(key), place);
                }
                self.open_field(node, "value", place);
            }
            _ => self.visit_binding(node, place),
        }
    }

    /// A parameter gives a new name. It uses none.
    fn visit_binding(&mut self, node: Node<'t>, place: Place) {
        let own = match node.kind() {
            "formal_parameters" => {
                let names = children(node).into_iter();
                let others = names.filter(|child| child.kind() != "identifier");
                self.open.extend(others.map(|child| (child, place)));
                return;
            }
            "required_parameter" | "optional_parameter" => node.child_by_field_name("pattern"),
            "arrow_function" => node.child_by_field_name("parameter"),
            _ => None,
        };
        let own = own.filter(|own| own.kind() == "identifier");
        self.open_all_but(node, own, place);
    }

    fn name(&mut self, node: Node<'t>, place: Place) {
        let name = self.text(node);
        // The parser lost the `export` before a class, so it is unknown what the file exports.
        self.strings.broken |= name == "export";
        if !is_object_of_a_member(node) {
            self.bare.insert(name, node.start_position().row + 1);
        }
        self.refer(Target::Name(name.to_string()), place);
    }

    fn member(&mut self, node: Node<'t>, place: Place) {
        for field in ["object", "module"] {
            self.open_field(node, field, place);
        }
        let name = self
            .field(node, "property")
            .or_else(|| self.field(node, "name"));
        // Every module has a `default`. The import before it says which one it is.
        if let Some(name) = name.filter(|name| *name != "default") {
            self.refer(Target::Member(name.to_string()), place);
        }
    }

    /// `whole` holds the definition with the words before it, `node` its body.
    fn define(&mut self, whole: Node<'t>, node: Node<'t>, kind: Kind, place: Place) {
        let name = whole
            .child_by_field_name("name")
            .or_else(|| whole.child_by_field_name("property"));
        let Some(name) = name.map(|name| self.text(name).to_string()) else {
            return self.open_children(node, place);
        };
        let bases = self.bases(node);
        self.define_as(name, whole, node, kind, bases, place);
    }

    fn define_as(
        &mut self,
        name: String,
        whole: Node<'t>,
        node: Node<'t>,
        kind: Kind,
        bases: Vec<Base>,
        place: Place,
    ) {
        let inside = Place {
            by: Some(self.file.definitions.len()),
        };
        let is_method = kind == Kind::Method;
        let is_private = name.starts_with('#') || self.has_modifier(whole, "private");
        let first = self.start_of(whole);
        self.file.definitions.push(Definition {
            kind,
            hook: self.hook(whole, &name, is_method),
            line: first + 1,
            end_line: whole.end_position().row + 1,
            parent: place.by,
            bases,
            public: is_method && !is_private,
            // A class in a test often stands in for one of the browser.
            implicit: is_method && (name == "constructor" || self.file.is_test),
            name,
            picks_methods: None,
            unwritten: false,
        });
        let own = whole
            .child_by_field_name("name")
            .or_else(|| whole.child_by_field_name("property"));
        self.open_all_but(node, own.filter(|_| whole == node), inside);
        if whole != node {
            let value = Some(node);
            let parts = children(whole).into_iter();
            let parts = parts.filter(|part| Some(*part) != value && Some(*part) != own);
            self.open.extend(parts.map(|part| (part, inside)));
        }
    }

    /// `export const a = ..` starts at `export`.
    fn start_of(&self, node: Node<'t>) -> usize {
        let mut start = node;
        while let Some(parent) = start.parent().filter(|parent| {
            matches!(
                parent.kind(),
                "export_statement" | "lexical_declaration" | "variable_declaration"
            )
        }) {
            start = parent;
        }
        start.start_position().row
    }

    fn has_modifier(&self, node: Node<'t>, word: &str) -> bool {
        let mut modifiers = children(node).into_iter();
        modifiers.any(|part| part.kind() == "accessibility_modifier" && self.text(part) == word)
    }

    fn hook(&self, node: Node<'t>, name: &str, is_method: bool) -> Option<String> {
        if let Some(decorator) = decorator_of(node) {
            let text = self.text(decorator);
            let text = text.split(['(', '\n']).next().unwrap_or(text);
            return Some(format!("the decorator `{text}` may register it"));
        }
        (is_method && HOOKS.contains(&name))
            .then(|| "JavaScript or a library may call it by its name".to_string())
    }

    fn bases(&self, node: Node<'t>) -> Vec<Base> {
        let parts = children(node);
        let heritage = parts.iter().find(|part| part.kind() == "class_heritage");
        let Some(heritage) = heritage else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for part in children(*heritage) {
            match part.kind() {
                "extends_clause" => {
                    found.extend(
                        part.child_by_field_name("value")
                            .map(|node| self.base(node)),
                    );
                }
                "implements_clause" => {
                    found.extend(children(part).into_iter().map(|node| self.base(node)));
                }
                _ => found.push(self.base(part)),
            }
        }
        found
    }

    fn base(&self, node: Node<'t>) -> Base {
        let text = self.text(node);
        let text = text.split('<').next().unwrap_or(text).trim();
        let (module, name) = match text.rsplit_once('.') {
            Some((module, name)) => (Some(module.to_string()), name),
            None => (None, text),
        };
        Base {
            plain: name == "Error" || name.ends_with("Error"),
            name: name.to_string(),
            module,
        }
    }

    fn method(&mut self, whole: Node<'t>, node: Node<'t>, place: Place) {
        let name = whole
            .child_by_field_name("name")
            .or_else(|| whole.child_by_field_name("property"));
        if name.is_none_or(|name| name.kind() == "computed_property_name") {
            return self.open_children(whole, place);
        }
        self.define(whole, node, Kind::Method, place);
    }

    /// `handle = () => {}` in a class
    fn class_field(&mut self, node: Node<'t>, place: Place) {
        let value = node.child_by_field_name("value");
        match value.filter(|value| FUNCTIONS.contains(&value.kind())) {
            Some(value) => self.method(node, value, place),
            None => {
                let name = node
                    .child_by_field_name("name")
                    .or_else(|| node.child_by_field_name("property"));
                self.open_all_but(node, name, place);
            }
        }
    }

    fn mark_unwritten(&mut self, place: Place) {
        // The class has no method for it yet, so note it as one that a subclass has to write.
        if let Some(class) = place.by {
            self.file.definitions[class].unwritten = true;
        }
    }

    fn variable(&mut self, node: Node<'t>, place: Place) {
        let name = node.child_by_field_name("name");
        let value = node.child_by_field_name("value");
        if let (Some(name), Some(value)) = (name, value) {
            if let Some(module) = self.required(value) {
                self.is_module = true;
                return self.bind_required(name, &module);
            }
            if name.kind() == "identifier" && FUNCTIONS.contains(&value.kind()) {
                return self.define(node, value, kind_of(value), place);
            }
        }
        self.open_all_but(node, name.filter(|name| name.kind() == "identifier"), place);
    }

    /// The module in `require('./module')`, also behind `await import(..)`
    fn required(&mut self, node: Node<'t>) -> Option<String> {
        let call = match node.kind() {
            "await_expression" => node.named_child(0)?,
            _ => node,
        };
        let function = call.child_by_field_name("function")?;
        if !matches!(self.text(function), "require" | "import") {
            return None;
        }
        let path = call.child_by_field_name("arguments")?.named_child(0)?;
        Some(self.loaded(path)?.to_string())
    }

    /// Note the path of an import, and give the name of its module.
    fn loaded(&mut self, path: Node<'t>) -> Option<&'a str> {
        let text = self.text(path);
        if path.kind() != "string" {
            let line = path.start_position().row + 1;
            self.strings.loader.get_or_insert(line);
            return None;
        }
        let text = text.trim_matches(['"', '\'']);
        self.strings.modules.push(text.to_string());
        Some(text)
    }

    /// `const { a, b: c } = require(..)` or `const all = require(..)`
    fn bind_required(&mut self, name: Node<'t>, module: &str) {
        let line = name.start_position().row + 1;
        if name.kind() == "identifier" {
            return self.bind_whole(self.text(name), module);
        }
        for part in children(name) {
            let (outer, inner) = match part.kind() {
                "shorthand_property_identifier_pattern" => (self.text(part), self.text(part)),
                "pair_pattern" => (
                    self.field(part, "key").unwrap_or_default(),
                    self.field(part, "value").unwrap_or_default(),
                ),
                "object_assignment_pattern" => {
                    let name = self.field(part, "left").unwrap_or_default();
                    (name, name)
                }
                _ => {
                    let module = self.module_of(module);
                    self.strings.taken_modules.push((module, line));
                    continue;
                }
            };
            self.bind(inner, module, outer);
        }
    }

    /// The name of the module that a path stands for: `b` for `./a/b.js`, the folder for `.`.
    fn module_of(&self, path: &str) -> String {
        let (path, folder) = (path.trim_end_matches('/'), self.file.path.parent());
        let place = match path.rsplit('/').next() {
            Some("." | "..") => folder.map(|folder| normal(&folder.join(path))),
            _ => Some(PathBuf::from(without_ending(path))),
        };
        let last = place.as_deref().and_then(Path::file_name);
        last.and_then(|name| name.to_str())
            .unwrap_or(path)
            .to_string()
    }

    fn bind(&mut self, own: &str, module: &str, name: &str) {
        let module = Some(self.module_of(module));
        let imports = self.file.imports.entry(own.to_string()).or_default();
        imports.push(Import {
            module,
            name: name.to_string(),
        });
    }

    fn bind_whole(&mut self, own: &str, module: &str) {
        let whole = (own.to_string(), self.module_of(module));
        self.whole_modules.push(whole);
        self.bind(own, module, "default");
    }

    fn import(&mut self, node: Node<'t>) {
        self.is_module = true;
        let source = node.child_by_field_name("source").or_else(|| {
            let clause = node.named_child(0)?;
            clause.child_by_field_name("source")
        });
        let Some(module) = source.and_then(|source| self.loaded(source)) else {
            return;
        };
        for clause in children(node) {
            match clause.kind() {
                "import_require_clause" => self.bind_first(clause, module),
                "import_clause" => {
                    for part in children(clause) {
                        self.imports_of(part, module);
                    }
                }
                _ => {}
            }
        }
    }

    /// `import name = require(..)` and `* as name`
    fn bind_first(&mut self, node: Node<'t>, module: &str) {
        if let Some(name) = node.named_child(0) {
            self.bind_whole(self.text(name), module);
        }
    }

    fn imports_of(&mut self, part: Node<'t>, module: &str) {
        match part.kind() {
            "identifier" => self.bind(self.text(part), module, "default"),
            "namespace_import" => self.bind_first(part, module),
            "named_imports" => {
                for (outer, inner) in self.specifiers(part) {
                    self.bind(inner, module, outer);
                }
            }
            _ => {}
        }
    }

    /// `a as b`: the name on the left, and the one on the right or the same.
    fn specifiers(&self, list: Node<'t>) -> Vec<(&'a str, &'a str)> {
        let parts = children(list).into_iter();
        let parts = parts.filter(|part| part.kind().ends_with("_specifier"));
        parts
            .map(|part| {
                let text = self.text(part);
                let text = text.strip_prefix("type ").unwrap_or(text);
                let mut words = text.split_whitespace();
                let first = words.next().unwrap_or(text);
                (first, words.last().unwrap_or(first))
            })
            .collect()
    }

    fn export(&mut self, node: Node<'t>, place: Place) {
        self.is_module = true;
        let source = node.child_by_field_name("source");
        let module = source.and_then(|source| self.loaded(source));
        for part in children(node) {
            match part.kind() {
                "export_clause" => self.export_list(part, module),
                "namespace_export" => self.export_all(part, module),
                "decorator" => self.open.push((part, place)),
                _ => {}
            }
        }
        if !self.export_new(node, place) && module.is_none() {
            self.export_assigned(node, place);
        }
    }

    /// `export = name`
    fn export_assigned(&mut self, node: Node<'t>, place: Place) {
        let rest = children(node).into_iter();
        let rest = rest.filter(|part| !matches!(part.kind(), "export_clause" | "decorator"));
        self.open.extend(rest.map(|part| (part, place)));
    }

    /// `export * as name from './module'`
    fn export_all(&mut self, node: Node<'t>, module: Option<&'a str>) {
        let line = node.start_position().row + 1;
        let module = module.map(|module| self.module_of(module));
        let taken = module.map(|module| (module, line));
        self.strings.taken_modules.extend(taken);
    }

    /// The statement defines what it exports: `export class A {}` or `export default value`
    fn export_new(&mut self, node: Node<'t>, place: Place) -> bool {
        let is_default = self.text(node).starts_with("export default")
            || children_with_tokens(node).any(|part| part.kind() == "default");
        if let Some(declared) = node.child_by_field_name("declaration") {
            self.export_declaration(declared, is_default);
            self.open.push((declared, place));
        } else if let Some(value) = node.child_by_field_name("value") {
            match value.kind() {
                // Whoever imports the object can go through all of it.
                "object" => self.open.push((value, place)),
                _ => self.export_value(value, "default", place),
            }
        } else {
            return false;
        }
        true
    }

    fn export_list(&mut self, list: Node<'t>, module: Option<&'a str>) {
        for (inner, outer) in self.specifiers(list) {
            match module {
                // The module passes the name on. Whoever imports it here means the other file.
                Some(module) => {
                    let own = format!("{module} {inner}");
                    self.bind(&own, module, inner);
                    self.alias(outer, &own);
                }
                None => self.alias(outer, inner),
            }
        }
    }

    fn alias(&mut self, outer: &str, inner: &str) {
        self.exported.push(inner.to_string());
        let names = self.file.aliases.entry(outer.to_string()).or_default();
        names.push(inner.to_string());
    }

    fn export_declaration(&mut self, node: Node<'t>, is_default: bool) {
        let declared = match node.kind() {
            "lexical_declaration" | "variable_declaration" => children(node),
            _ => vec![node],
        };
        let names = declared.iter().filter_map(|part| self.field(*part, "name"));
        for name in names.collect::<Vec<_>>() {
            self.alias(name, name);
            if is_default {
                self.alias("default", name);
            }
        }
    }

    /// `export default value` or `module.exports.name = value`
    fn export_value(&mut self, value: Node<'t>, name: &str, place: Place) {
        match value.kind() {
            "identifier" => self.alias(name, self.text(value)),
            "object" => self.export_object(value, place),
            kind if FUNCTIONS.contains(&kind) => {
                let own = self.field(value, "name").unwrap_or(name);
                self.alias(name, own);
                let bases = self.bases(value);
                let kind = kind_of(value);
                let whole = value.parent().unwrap_or(value);
                self.define_as(own.to_string(), whole, value, kind, bases, place);
            }
            _ => self.open.push((value, place)),
        }
    }

    /// `module.exports = { a, b: c }`
    fn export_object(&mut self, object: Node<'t>, place: Place) {
        for part in children(object) {
            let value = part.child_by_field_name("value");
            let named = value.filter(|value| value.kind() == "identifier");
            match (part.kind(), named) {
                ("shorthand_property_identifier", _) => {
                    let name = self.text(part);
                    self.alias(name, name);
                }
                ("pair", Some(value)) => {
                    let key = self.field(part, "key").unwrap_or_default();
                    let own = self.text(value);
                    self.alias(key.trim_matches(['"', '\'']), own);
                }
                _ => self.open.push((part, place)),
            }
        }
    }

    fn call(&mut self, node: Node<'t>, place: Place) {
        let line = node.start_position().row + 1;
        if let Some(module) = self.required(node) {
            self.is_module = true;
            // `require('./a').b` names what it takes.
            let member = node.parent().filter(|parent| {
                parent.kind() == "member_expression"
                    && !matches!(self.field(*parent, "property"), Some("then" | "catch"))
            });
            match member.and_then(|member| self.field(member, "property")) {
                Some(name) => {
                    let own = format!("{module} {name}");
                    self.bind(&own, &module, name);
                    self.refer(Target::Name(own), place);
                }
                None => {
                    let module = self.module_of(&module);
                    self.strings.taken_modules.push((module, line));
                }
            }
            return;
        }
        let function = node.child_by_field_name("function");
        if let Some(object) = function.filter(|function| function.kind() == "subscript_expression")
        {
            self.computed_call(object, place);
        }
        self.open_children(node, place);
    }

    /// `this[name]()` calls any method of the class, `object[name]()` any method at all.
    fn computed_call(&mut self, object: Node<'t>, place: Place) {
        let Some(index) = object.child_by_field_name("index") else {
            return;
        };
        if matches!(index.kind(), "string" | "number") || self.beginning(index).is_some() {
            return;
        }
        let line = object.start_position().row + 1;
        if self.field(object, "object") != Some("this") {
            self.strings.walks_class.get_or_insert(line);
        }
        self.pick_methods(line, place);
    }

    fn pick_methods(&mut self, line: usize, place: Place) {
        let mut around = place.by;
        while let Some(index) = around {
            let definition = &mut self.file.definitions[index];
            if definition.kind == Kind::Class {
                definition.picks_methods.get_or_insert(line);
                return;
            }
            around = definition.parent;
        }
    }

    /// The part of a computed name that the code tells: `on` in `` `on${name}` ``.
    fn beginning(&self, node: Node<'t>) -> Option<&'a str> {
        let first = match node.kind() {
            "template_string" => node.named_child(0),
            "binary_expression" => node.child_by_field_name("left")?.named_child(0),
            _ => None,
        };
        let first = first.filter(|first| first.kind() == "string_fragment")?;
        Some(self.text(first)).filter(|text| text.len() > 1 && is_name(text))
    }

    fn subscript(&mut self, node: Node<'t>, place: Place) {
        let line = node.start_position().row + 1;
        if let Some(index) = node.child_by_field_name("index") {
            if let Some(beginning) = self.beginning(index) {
                self.strings.prefixes.push((beginning.to_string(), line));
            } else if index.kind() == "string" {
                let name = self.text(index).trim_matches(['"', '\'']).to_string();
                self.refer(Target::Member(name), place);
            } else if index.kind() != "number" {
                self.take_any(node, line, place);
            }
        }
        self.open_children(node, place);
    }

    /// Any export of the module: `module[name]`
    fn take_any(&mut self, node: Node<'t>, line: usize, place: Place) {
        match self.field(node, "object") {
            Some("this") => self.pick_methods(line, place),
            Some(object) => drop(self.bare.insert(object, line)),
            None => {}
        }
    }

    fn assign(&mut self, node: Node<'t>, place: Place) {
        let left = self.field(node, "left").unwrap_or_default();
        let exported = left
            .strip_prefix("module.exports")
            .or_else(|| left.strip_prefix("exports"));
        let name = match exported {
            Some("") => Some("default"),
            Some(rest) => rest.strip_prefix('.').filter(|name| is_name(name)),
            None => None,
        };
        if let (Some(name), Some(value)) = (name, node.child_by_field_name("right")) {
            self.is_module = true;
            return self.export_value(value, name, place);
        }
        self.open_children(node, place);
    }

    fn string(&mut self, node: Node<'t>) {
        let text = self.text(node).trim_matches(['"', '\'']);
        self.names_in(text, node.start_position().row + 1);
    }

    fn template(&mut self, node: Node<'t>, place: Place) {
        for part in children(node) {
            match part.kind() {
                "string_fragment" => {
                    self.names_in(self.text(part), part.start_position().row + 1);
                }
                _ => self.open.push((part, place)),
            }
        }
    }

    fn names_in(&mut self, text: &str, line: usize) {
        if text.contains('/') && !text.contains(char::is_whitespace) {
            self.strings.paths.push(text.to_string());
        } else if text.split(['.', ':', '#']).all(is_name) {
            let names = text.split(['.', ':', '#']);
            let names = names.map(|name| (name.to_string(), line));
            self.strings.names.extend(names);
        } else if text.contains(|c: char| c.is_whitespace() || c == '(') {
            self.strings.texts.push((text.to_string(), line));
        }
    }

    /// `/* exported name */` tells a linter that a page uses it.
    fn comment(&mut self, node: Node<'t>, place: Place) {
        let text = self.text(node);
        if let Some((_, names)) = text.split_once("exported ") {
            for name in words(names).map(str::to_string) {
                self.refer(Target::Name(name), place);
            }
        }
    }

    fn finish(mut self) -> Strings {
        self.mark_public();
        // `Object.keys(module)` or `{ ...module }` takes all that the module exports.
        for (own, module) in &self.whole_modules {
            if let Some(line) = self.bare.get(own.as_str()) {
                self.strings.taken_modules.push((module.clone(), *line));
            }
        }
        // Every script of a page shares its names with the others.
        self.file.star_import = true;
        self.file.hides_names = self.is_module && !self.strings.broken;
        self.file.sealed = self.file.hides_names && !self.source.contains("eval(");
        self.strings
    }

    fn mark_public(&mut self) {
        let exported = std::mem::take(&mut self.exported);
        let exported: HashSet<&str> = exported.iter().map(String::as_str).collect();
        let definitions = self.file.definitions.iter_mut();
        for definition in definitions.filter(|d| d.parent.is_none() && d.kind != Kind::Method) {
            let name = definition.name.as_str();
            definition.public = !self.is_module || exported.contains(name);
            if definition.public && FRAMEWORK_EXPORTS.contains(&name) {
                let reason = "a framework may load it by its name".to_string();
                definition.hook.get_or_insert(reason);
            }
        }
    }
}

fn kind_of(value: Node<'_>) -> Kind {
    match value.kind() {
        "class" => Kind::Class,
        _ => Kind::Function,
    }
}

fn children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    let children = node.named_children(&mut cursor);
    children.collect()
}

fn children_with_tokens<'t>(node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    let mut cursor = node.walk();
    let children: Vec<_> = node.children(&mut cursor).collect();
    children.into_iter()
}

fn is_object_of_a_member(node: Node<'_>) -> bool {
    node.parent().is_some_and(|parent| {
        matches!(
            parent.kind(),
            "member_expression" | "nested_type_identifier" | "subscript_expression"
        ) && parent.child_by_field_name("index") != Some(node)
    })
}

/// It stands in the node, before it, or before the `export` around it.
fn decorator_of<'t>(node: Node<'t>) -> Option<Node<'t>> {
    let is_decorator = |node: &Node<'t>| node.kind() == "decorator";
    let inside = children(node).into_iter().find(is_decorator);
    let around = node.parent().filter(|p| p.kind() == "export_statement");
    let around = around.and_then(|parent| children(parent).into_iter().find(is_decorator));
    let before = node.prev_named_sibling().filter(is_decorator);
    inside.or(around).or(before)
}

/// Without `.` and `..`
pub(super) fn normal(path: &Path) -> PathBuf {
    let mut found = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(found.pop()),
            Component::CurDir => {}
            part => found.push(part),
        }
    }
    found
}

/// `a/b` for `a/b.js` and for `a/b/index.js`
pub(super) fn without_ending(path: &str) -> &str {
    let endings = [
        ".d.ts", ".tsx", ".ts", ".mts", ".cts", ".jsx", ".js", ".mjs", ".cjs",
    ];
    let mut endings = endings.iter();
    let cut = endings.find_map(|ending| path.strip_suffix(ending));
    let cut = cut.unwrap_or(path);
    cut.strip_suffix("/index").unwrap_or(cut)
}
