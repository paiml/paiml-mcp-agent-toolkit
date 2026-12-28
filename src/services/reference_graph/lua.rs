//! Reads one Lua file into definitions and references.

use super::mentions::is_name;
use super::project::Strings;
use super::{Base, Definition, Kind, Reference, SourceFile, Target};
use tree_sitter::{Node, Parser};

/// Functions that only look at a table, so that it goes nowhere.
const LOOKS: &[&str] = &[
    "setmetatable",
    "getmetatable",
    "type",
    "assert",
    "rawget",
    "tostring",
];

/// Fill `file` from `source`. The caller has set the path, the module and `is_test`.
pub(super) fn read(source: &str, file: &mut SourceFile) -> Option<Strings> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_lua::LANGUAGE.into())
        .ok()?;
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
    let mut strings = reader.strings;
    for definition in &mut file.definitions {
        // `local name`, and further down `function name() end`
        let is_global = definition.kind == Kind::Function && definition.public;
        definition.public &= !(is_global && strings.tables.locals.contains(&definition.name));
        if is_global && definition.public && !file.is_test {
            let reason = "the program that runs the script may call a global function";
            definition.hook = Some(reason.to_string());
        }
    }
    file.star_import = true;
    file.hides_names = true;
    file.sealed = !strings.broken;
    strings.names.sort();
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

    fn open_children(&mut self, node: Node<'t>, by: Option<usize>) {
        self.open
            .extend(children(node).into_iter().map(|part| (part, by)));
    }

    fn visit(&mut self, node: Node<'t>, by: Option<usize>) {
        match node.kind() {
            "function_declaration" => self.function(node, by),
            "variable_declaration" => self.local(node, by),
            "assignment_statement" => self.assignment(node, false, by),
            "return_statement" => self.returned(node, by),
            _ => self.visit_expression(node, by),
        }
    }

    fn visit_expression(&mut self, node: Node<'t>, by: Option<usize>) {
        match node.kind() {
            "function_call" => self.call(node, by),
            "dot_index_expression" | "method_index_expression" => self.member(node, by),
            "bracket_index_expression" => self.computed(node, by),
            "binary_expression" => self.combined(node, by),
            _ => self.visit_name(node, by),
        }
    }

    /// `local handler = "_handle_" .. event`, which a later line can look up
    fn combined(&mut self, node: Node<'t>, by: Option<usize>) {
        let parts = children(node);
        let texts = parts.iter().filter(|part| part.kind() == "string");
        let mut texts = texts.map(|part| self.content(*part));
        let is_part = |text: &str| is_name(text) && text.len() > 3 && text.contains('_');
        if texts.any(is_part) {
            self.joins(node, node.start_position().row + 1);
        }
        self.open_children(node, by);
    }

    fn visit_name(&mut self, node: Node<'t>, by: Option<usize>) {
        match node.kind() {
            "identifier" => self.refer(Target::Name(self.text(node).to_string()), by),
            "field" => self.field(node, by),
            "string" => self.string(node),
            "parameters" => {}
            _ => self.open_children(node, by),
        }
    }

    /// `table.name` and `table:name`
    fn member(&mut self, node: Node<'t>, by: Option<usize>) {
        let parts = children(node);
        self.open.extend(parts.first().map(|table| (*table, by)));
        if let Some(name) = parts.last() {
            self.refer(Target::Member(self.text(*name).to_string()), by);
        }
    }

    /// `{ name = 1 }` has a name, and `{ [name] = 1 }` uses one.
    fn field(&mut self, node: Node<'t>, by: Option<usize>) {
        let is_computed = node.child(0).is_some_and(|first| first.kind() == "[");
        let name = node.child_by_field_name("name").filter(|_| is_computed);
        let value = node.child_by_field_name("value");
        let parts = name.into_iter().chain(value);
        self.open.extend(parts.map(|part| (part, by)));
    }

    fn refer(&mut self, to: Target, by: Option<usize>) {
        self.file.references.push(Reference { by, to });
    }

    /// `function name()`, `local function name()` and `function table.name()`
    fn function(&mut self, node: Node<'t>, by: Option<usize>) {
        let is_local = node.child(0).is_some_and(|first| first.kind() == "local");
        let Some(name) = node.child_by_field_name("name") else {
            return self.open_children(node, by);
        };
        let inside = self.define(name, node, node, is_local, by);
        let body = node.child_by_field_name("body");
        self.open.extend(body.map(|body| (body, inside)));
    }

    /// Give the function a name, and return its index.
    fn define(
        &mut self,
        name: Node<'t>,
        whole: Node<'t>,
        function: Node<'t>,
        is_local: bool,
        by: Option<usize>,
    ) -> Option<usize> {
        let parts = children(name);
        let table = parts.first().filter(|_| parts.len() > 1);
        let name = self.text(parts.last().copied().unwrap_or(name));
        if !is_name(name) {
            return by;
        }
        self.open.extend(table.map(|table| (*table, by)));
        let table = table.map(|table| Base {
            name: self.text(*table).to_string(),
            module: None,
            plain: false,
        });
        let is_run = self.file.is_test && name.to_lowercase().starts_with("test");
        let kinds = [Kind::Function, Kind::Method];
        self.file.definitions.push(Definition {
            kind: kinds[usize::from(table.is_some())],
            name: name.to_string(),
            line: whole.start_position().row + 1,
            end_line: function.end_position().row + 1,
            parent: by.filter(|_| is_local),
            bases: table.into_iter().collect(),
            public: !is_local,
            hook: None,
            // Lua itself calls `__index` and the others.
            implicit: is_run || name.starts_with("__"),
            picks_methods: None,
            unwritten: false,
        });
        Some(self.file.definitions.len() - 1)
    }

    fn local(&mut self, node: Node<'t>, by: Option<usize>) {
        for part in children(node) {
            match part.kind() {
                "assignment_statement" => self.assignment(part, true, by),
                "variable_list" => self.note_locals(part),
                "identifier" => drop(
                    self.strings
                        .tables
                        .locals
                        .insert(self.text(part).to_string()),
                ),
                _ => self.open.push((part, by)),
            }
        }
    }

    fn note_locals(&mut self, list: Node<'t>) {
        let names = children(list)
            .into_iter()
            .filter(|part| part.kind() == "identifier");
        let names: Vec<String> = names.map(|name| self.text(name).to_string()).collect();
        self.strings.tables.locals.extend(names);
    }

    fn assignment(&mut self, node: Node<'t>, is_local: bool, by: Option<usize>) {
        let parts = children(node);
        let of = |kind: &str| parts.iter().find(|part| part.kind() == kind).copied();
        let names = of("variable_list").map_or(Vec::new(), children);
        let values = of("expression_list").map_or(Vec::new(), children);
        if let Some(list) = of("variable_list").filter(|_| is_local) {
            self.note_locals(list);
        }
        for (i, name) in names.iter().enumerate() {
            let value = values.get(i).copied();
            self.assign(*name, value, node, is_local, by);
        }
        let others = values.iter().skip(names.len());
        self.open.extend(others.map(|value| (*value, by)));
    }

    fn assign(
        &mut self,
        name: Node<'t>,
        value: Option<Node<'t>>,
        whole: Node<'t>,
        is_local: bool,
        by: Option<usize>,
    ) {
        let is_function = |value: &Node<'t>| value.kind() == "function_definition";
        if let Some(function) = value.filter(is_function) {
            let inside = match name.kind() {
                "bracket_index_expression" => {
                    self.computed(name, by);
                    by
                }
                _ => self.define(name, whole, function, is_local, by),
            };
            let body = function.child_by_field_name("body");
            return self.open.extend(body.map(|body| (body, inside)));
        }
        self.note_table(name, value);
        if name.kind() == "bracket_index_expression" {
            self.open.push((name, by));
        } else if name.kind() != "identifier" {
            // Only the table before the last name is used: `table.name = value`
            let table = name.named_child(0);
            self.open.extend(table.map(|table| (table, by)));
        }
        self.open.extend(value.map(|value| (value, by)));
    }

    /// `name = {}` and `name = require('module')`
    fn note_table(&mut self, name: Node<'t>, value: Option<Node<'t>>) {
        let Some(value) = value else {
            return;
        };
        let name = self.text(name).to_string();
        if let Some(module) = self.module_in(value) {
            self.strings.tables.required.push((name, module));
        } else if self.makes_a_table(value) {
            self.strings.tables.made.insert(name);
        } else {
            self.strings.tables.given.insert(name);
        }
    }

    /// The module in `require('module')`
    fn module_in(&self, call: Node<'t>) -> Option<String> {
        let name = call.child_by_field_name("name")?;
        let arguments = children(call.child_by_field_name("arguments")?);
        let module = arguments.first().filter(|part| part.kind() == "string")?;
        (self.text(name) == "require").then(|| self.content(*module).replace('/', "."))
    }

    /// `{}` and `setmetatable({}, other)`
    fn makes_a_table(&self, value: Node<'t>) -> bool {
        match value.kind() {
            "table_constructor" => true,
            "function_call" => {
                let name = value.child_by_field_name("name");
                name.is_some_and(|name| self.text(name) == "setmetatable")
            }
            "binary_expression" => children(value)
                .into_iter()
                .any(|part| self.makes_a_table(part)),
            _ => false,
        }
    }

    fn returned(&mut self, node: Node<'t>, by: Option<usize>) {
        let is_last = node.parent().is_some_and(|parent| parent.kind() == "chunk");
        let value = node.named_child(0);
        let value = value.and_then(|list| match list.kind() {
            "expression_list" => list.named_child(0),
            _ => Some(list),
        });
        if let Some(value) = value.filter(|value| value.kind() == "identifier") {
            let name = self.text(value).to_string();
            let line = node.start_position().row + 1;
            let tables = &mut self.strings.tables;
            match is_last {
                true => tables.returned = Some(name),
                false => drop(tables.taken.entry(name).or_insert(line)),
            }
        }
        self.open_children(node, by);
    }

    fn call(&mut self, node: Node<'t>, by: Option<usize>) {
        let called = node
            .child_by_field_name("name")
            .map_or("", |name| self.text(name));
        let arguments = node.child_by_field_name("arguments");
        let arguments = arguments.map_or(Vec::new(), children);
        let line = node.start_position().row + 1;
        if called == "require" || called.ends_with("pcall") || called == "dofile" {
            self.required(&arguments, line);
        }
        if matches!(called, "load" | "loadstring") {
            self.strings.loader.get_or_insert(line);
        }
        if !LOOKS.contains(&called) {
            arguments.iter().for_each(|part| self.take(*part, line));
        }
        self.open_children(node, by);
    }

    /// Something gets the whole table: `register(table)` and `register(require('module'))`
    fn take(&mut self, table: Node<'t>, line: usize) {
        let name = self.text(table).to_string();
        let module = self.module_in(table);
        if module.is_none() && table.kind() != "identifier" {
            return;
        }
        let tables = &mut self.strings.tables;
        let module = module.map(|module| (name.clone(), module));
        tables.required.extend(module);
        tables.taken.entry(name).or_insert(line);
    }

    fn required(&mut self, arguments: &[Node<'t>], line: usize) {
        for argument in arguments {
            match argument.kind() {
                "string" => {
                    let module = self.content(*argument);
                    let module = module.strip_suffix(".lua").unwrap_or(module);
                    self.strings.modules.push(module.replace('/', "."));
                }
                "identifier" if self.text(*argument) == "require" => {}
                _ => drop(self.strings.loader.get_or_insert(line)),
            }
        }
    }

    /// `table[name]`, and `table["on_" .. name]`
    fn computed(&mut self, node: Node<'t>, by: Option<usize>) {
        let parts = children(node);
        if let [table, index] = parts.as_slice() {
            let line = node.start_position().row + 1;
            match index.kind() {
                "string" | "number" => {}
                "binary_expression" if self.joins(*index, line) => {}
                _ => {
                    let table = self.text(*table).to_string();
                    self.strings.tables.taken.entry(table).or_insert(line);
                }
            }
        }
        self.open_children(node, by);
    }

    /// Note the fixed beginning or end of a name.
    fn joins(&mut self, node: Node<'t>, line: usize) -> bool {
        let parts = children(node);
        let text = |part: Option<&Node<'t>>| {
            let part = part.filter(|part| part.kind() == "string")?;
            Some((self.content(*part).to_string(), line)).filter(|(text, _)| !text.is_empty())
        };
        let (prefix, suffix) = (text(parts.first()), text(parts.last()));
        let found = prefix.is_some() || suffix.is_some();
        self.strings.prefixes.extend(prefix);
        self.strings.suffixes.extend(suffix);
        found
    }

    fn content(&self, string: Node<'t>) -> &'a str {
        let content = string.child_by_field_name("content");
        content.map_or("", |content| self.text(content))
    }

    fn string(&mut self, node: Node<'t>) {
        let line = node.start_position().row + 1;
        let text = self.content(node);
        if text.split(['.', ':']).all(is_name) {
            let names = text.split(['.', ':']).map(|name| (name.to_string(), line));
            self.strings.names.extend(names);
        } else {
            self.strings.texts.push((text.to_string(), line));
        }
    }
}

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let parts = node.named_children(&mut cursor);
    parts.filter(|part| part.kind() != "comment").collect()
}
