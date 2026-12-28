//! Reads one Python file into definitions and references.

use super::{Base, Definition, Import, Kind, Reference, SourceFile, Target};
use std::collections::HashMap;
use tree_sitter::{Node, Parser};

/// Decorators that leave the function under its own name and tell nobody else about it.
const PLAIN_DECORATORS: &[&str] = &[
    "abstractclassmethod",
    "abstractmethod",
    "abstractproperty",
    "abstractstaticmethod",
    "asynccontextmanager",
    "cache",
    "cached_property",
    "classmethod",
    "contextmanager",
    "dataclass",
    "deleter",
    "deprecated",
    "final",
    "getter",
    "lru_cache",
    "no_type_check",
    "overload",
    "override",
    "property",
    "runtime_checkable",
    "setter",
    "staticmethod",
    "total_ordering",
    "unique",
    "wraps",
];

/// Base classes of the standard library that call no method by name and keep no list of their
/// subclasses that a program reads.
const PLAIN_BASES: &[&str] = &[
    "ABC",
    "BaseException",
    "Enum",
    "Exception",
    "Flag",
    "Generic",
    "IntEnum",
    "IntFlag",
    "NamedTuple",
    "OrderedDict",
    "Protocol",
    "StrEnum",
    "TypedDict",
    "Warning",
    "bool",
    "bytes",
    "defaultdict",
    "dict",
    "float",
    "frozenset",
    "int",
    "list",
    "namedtuple",
    "object",
    "set",
    "str",
    "tuple",
    "type",
];

/// An object with these methods can stand in for a file, which needs no base class.
const FILE_METHODS: &[&str] = &[
    "close",
    "fileno",
    "flush",
    "isatty",
    "read",
    "readable",
    "readinto",
    "readline",
    "readlines",
    "seek",
    "seekable",
    "tell",
    "truncate",
    "writable",
    "write",
    "writelines",
];

/// A tool that calls functions by names of its own.
struct Tool {
    tool: &'static str,
    names: Names,
}

enum Names {
    Beginning(&'static str),
    Any(&'static [&'static str]),
    /// In the file of this name.
    In(&'static str, &'static str),
}

impl Names {
    fn fit(&self, name: &str, module: &str) -> bool {
        match self {
            Names::Beginning(start) => name.starts_with(start),
            Names::Any(names) => names.contains(&name),
            Names::In(file, own) => *file == module && *own == name,
        }
    }
}

const TOOLS: &[Tool] = &[
    Tool {
        tool: "pytest",
        names: Names::Beginning("pytest_"),
    },
    Tool {
        tool: "Jupyter",
        names: Names::Beginning("_jupyter_"),
    },
    Tool {
        tool: "MkDocs",
        names: Names::Any(MKDOCS_EVENTS),
    },
    Tool {
        tool: "mypy",
        names: Names::Any(&["plugin"]),
    },
    Tool {
        tool: "Sphinx",
        names: Names::In("conf", "setup"),
    },
    Tool {
        tool: "a database migration",
        names: Names::Any(&["upgrade", "downgrade"]),
    },
    Tool {
        tool: "unittest",
        names: Names::Any(&["load_tests", "setUpModule", "tearDownModule"]),
    },
    Tool {
        tool: "IPython",
        names: Names::Any(&["load_ipython_extension", "unload_ipython_extension"]),
    },
];

const MKDOCS_EVENTS: &[&str] = &[
    "on_startup",
    "on_shutdown",
    "on_serve",
    "on_config",
    "on_pre_build",
    "on_files",
    "on_nav",
    "on_env",
    "on_post_build",
    "on_build_error",
    "on_pre_template",
    "on_template_context",
    "on_post_template",
    "on_pre_page",
    "on_page_read_source",
    "on_page_markdown",
    "on_page_content",
    "on_page_context",
    "on_post_page",
];

const LOOKUPS: &[&str] = &[
    "__dict__",
    "attrgetter",
    "getattr",
    "globals()",
    "hasattr",
    "locals()",
    "methodcaller",
    "vars(",
];

/// Methods that Python looks for on an import loader, a finder or a lock, which needs no base
/// class.
const PYTHON_HOOKS: &[&str] = &[
    "_acquire_restore",
    "_at_fork_reinit",
    "_decref_socketios",
    "_getAttributeNames",
    "_handle",
    "_is_owned",
    "_release_save",
    "_set_done",
    "create_module",
    "exec_module",
    "find_module",
    "find_spec",
    "get_code",
    "get_data",
    "get_filename",
    "get_source",
    "invalidate_caches",
    "is_package",
    "load_module",
];

/// Ways to load a module by a name that is data.
const LOADERS: &[&str] = &[
    "SourceFileLoader(",
    "__import__(",
    "exec(compile(",
    "import_module(",
    "iter_modules(",
    "load_module(",
    "module_from_spec(",
    "run_module(",
    "run_path(",
    "walk_packages(",
];

/// Ways to go through the contents of a module that another file holds.
const MODULE_WALKS: &[&str] = &[
    "__dict__.items(",
    "__dict__.values(",
    " dir(",
    "(dir(",
    "getmembers(",
    "vars(module",
    "vars(mod",
];

/// Ways to go through the methods of a class. An object's `__dict__` holds its data instead.
const CLASS_WALKS: &[&str] = &[" dir(", "(dir(", "getmembers("];

/// Ways to go through all definitions of a file.
const WALKS: &[&str] = &[
    "globals()",
    "locals().items()",
    "getmembers(",
    "sys.modules[__name__]",
];

/// What a file gives apart from its definitions: strings that may name a definition.
#[derive(Debug, Default)]
pub(crate) struct Strings {
    /// Each part of a string such as `"name"` or `"package.module:name"`, with its line.
    pub names: Vec<(String, usize)>,
    /// `f"visit_{kind}"`: the beginning of a name.
    pub prefixes: Vec<(String, usize)>,
    /// `f"{kind}_handler"`: the end of a name.
    pub suffixes: Vec<(String, usize)>,
    /// Longer texts, which can hold code, with their first lines.
    pub texts: Vec<(String, usize)>,
    /// Every module that the file imports, or may import: `folder.module`, `*.module` where the
    /// folder is not known, or `.module` where there is none.
    pub modules: Vec<String>,
    /// The line that loads modules whose names the program only knows while it runs.
    pub loader: Option<usize>,
    /// The line that goes through the contents of a module, or of a class.
    pub walks_module: Option<usize>,
    pub walks_class: Option<usize>,
    /// The line that takes something from an object by a computed name.
    pub takes_by_name: Option<usize>,
    /// The modules whose contents the file takes by computed names, or all at once.
    pub taken_modules: Vec<(String, usize)>,
    /// The parser did not understand a part of the file.
    pub broken: bool,
}

/// Fill `file` from `source`. The caller has set the path, the module and `is_test`.
pub(crate) fn read(source: &str, file: &mut SourceFile) -> Option<Strings> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .ok()?;
    let tree = parser.parse(source, None)?;
    let mut reader = Reader {
        source,
        file,
        strings: Strings {
            broken: tree.root_node().has_error(),
            loader: line_with(source, LOADERS),
            walks_module: line_with(source, MODULE_WALKS),
            walks_class: line_with(source, CLASS_WALKS),
            ..Strings::default()
        },
        modules: HashMap::new(),
        looks_up_names: LOOKUPS.iter().any(|lookup| source.contains(lookup)),
        open: vec![(tree.root_node(), Place::default())],
    };
    // A loop with its own stack: an expression can nest deeper than the stack of a thread.
    while let Some((node, place)) = reader.open.pop() {
        reader.visit(node, place);
    }
    reader.name_taken_modules();
    Some(reader.strings)
}

#[derive(Debug, Clone, Copy, Default)]
struct Place {
    /// The definition around the node.
    by: Option<usize>,
    /// A string here is a type, not data.
    in_type: bool,
}

impl Place {
    fn for_a_type(self) -> Place {
        Place {
            in_type: true,
            ..self
        }
    }
}

struct Reader<'a, 't> {
    source: &'a str,
    file: &'a mut SourceFile,
    strings: Strings,
    /// `import a.b as name`: the module by the name that the file gives it.
    modules: HashMap<String, String>,
    /// The file asks for definitions by a name that it holds as text.
    looks_up_names: bool,
    open: Vec<(Node<'t>, Place)>,
}

impl<'a, 't> Reader<'a, 't> {
    fn text(&self, node: Node<'_>) -> &'a str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    fn open_field(&mut self, node: Node<'t>, field: &str, place: Place) {
        if let Some(child) = node.child_by_field_name(field) {
            self.open.push((child, place));
        }
    }

    fn open_children(&mut self, node: Node<'t>, place: Place) {
        let mut cursor = node.walk();
        self.open
            .extend(node.named_children(&mut cursor).map(|child| (child, place)));
    }

    fn refer(&mut self, to: Target, place: Place) {
        self.file.references.push(Reference { by: place.by, to });
    }

    fn visit(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "decorated_definition" => self.decorated(node, place),
            "function_definition" | "class_definition" => self.define(node, &[], place),
            "assignment" | "augmented_assignment" => self.assign(node, place),
            _ => self.visit_import(node, place),
        }
    }

    fn visit_import(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "import_from_statement" => self.import_from(node),
            "import_statement" => self.import(node),
            "future_import_statement" => {}
            _ => self.visit_statement(node, place),
        }
    }

    fn visit_statement(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "call" => self.call(node, place),
            "string" => self.string(node, place),
            "comment" => self.comment(node, place),
            "expression_statement" if is_only_a_string(node) => {}
            "attribute" => {
                self.open_field(node, "object", place);
                if let Some(name) = node.child_by_field_name("attribute") {
                    self.refer(Target::Member(self.text(name).to_string()), place);
                }
            }
            _ => self.visit_name(node, place),
        }
    }

    fn visit_name(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "identifier" => self.refer(Target::Name(self.text(node).to_string()), place),
            "dotted_name" => self.dotted_name(node, place),
            "keyword_argument" => self.open_field(node, "value", place),
            _ => self.visit_parameter(node, place),
        }
    }

    fn visit_parameter(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "parameters" | "lambda_parameters" => self.parameters(node, place),
            "default_parameter" | "typed_parameter" | "typed_default_parameter" => {
                let name = node.child_by_field_name("name").or(node.named_child(0));
                self.parameter(name);
                self.open_field(node, "type", place);
                self.open_field(node, "value", place);
            }
            "type" => self.open_children(node, place.for_a_type()),
            _ => self.open_children(node, place),
        }
    }

    /// `a.b` in a `match` pattern: a name, and members of it.
    fn dotted_name(&mut self, node: Node<'t>, place: Place) {
        for (i, part) in self.text(node).split('.').enumerate() {
            let part = part.trim().to_string();
            let to = if i == 0 {
                Target::Name(part)
            } else {
                Target::Member(part)
            };
            self.refer(to, place);
        }
    }

    /// A parameter is a new name, so it uses nothing. In a test it asks for a fixture.
    fn parameter(&mut self, name: Option<Node<'t>>) {
        if let Some(name) = name.filter(|_| self.file.is_test) {
            let name = self.text(name).to_string();
            self.refer(Target::Member(name), Place::default());
        }
    }

    /// Names in `def f(a, *b)` stand in the tree as if they were used.
    fn parameters(&mut self, node: Node<'t>, place: Place) {
        let mut cursor = node.walk();
        for parameter in node.named_children(&mut cursor) {
            match parameter.kind() {
                "identifier" => self.parameter(Some(parameter)),
                "list_splat_pattern" | "dictionary_splat_pattern" => {}
                _ => self.open.push((parameter, place)),
            }
        }
    }

    fn decorated(&mut self, node: Node<'t>, place: Place) {
        let mut decorators = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "decorator" {
                decorators.push(self.text(child).trim_start_matches('@').trim());
                // The decorator runs when the code around the definition runs.
                self.open_children(child, place);
            }
        }
        if let Some(definition) = node.child_by_field_name("definition") {
            self.define(definition, &decorators, place);
        }
    }

    fn define(&mut self, node: Node<'t>, decorators: &[&str], place: Place) {
        let Some(name) = node.child_by_field_name("name").map(|n| self.text(n)) else {
            return;
        };
        let mut names = decorators.iter().filter_map(|name| last_part(name));
        if names.any(|name| name == "overload") {
            // It only gives a type to the function that follows under the same name.
            for field in ["parameters", "return_type"] {
                self.open_field(node, field, place.for_a_type());
            }
            return;
        }
        let kind = self.kind_of(node, place);
        let inside = Place {
            by: Some(self.file.definitions.len()),
            in_type: false,
        };
        let registers = decorators.iter().find(|decorator| !is_plain(decorator));
        let registers = registers
            .map(|decorator| format!("the decorator `@{}` may register it", short(decorator)));
        let (bases, metaclass) = self.superclasses(node, inside);
        self.file.definitions.push(Definition {
            kind,
            name: name.to_string(),
            line: node.start_position().row + 1,
            end_line: node.end_position().row + 1,
            parent: place.by,
            bases,
            hook: registers
                .or(metaclass)
                .or_else(|| self.called_by_a_tool(name, place))
                .or_else(|| self.is_a_doctest(name, node))
                .or_else(|| self.found_by_the_file(place))
                .or_else(|| self.is_deprecated(node, kind == Kind::Class)),
            implicit: self.is_implicit(name, kind, place),
            picks_methods: None,
            unwritten: self.is_unwritten(node),
        });
        // Default values and types are read when the function is defined. They count for the
        // function all the same: when nothing uses it, nothing needs them.
        for field in ["type_parameters", "parameters", "body"] {
            self.open_field(node, field, inside);
        }
        self.open_field(node, "return_type", inside.for_a_type());
    }

    fn kind_of(&self, node: Node<'t>, place: Place) -> Kind {
        let around = place.by.map(|by| self.file.definitions[by].kind);
        match (node.kind(), around) {
            ("class_definition", _) => Kind::Class,
            (_, Some(Kind::Class)) => Kind::Method,
            _ => Kind::Function,
        }
    }

    /// The base classes, and a metaclass that may keep a list of its classes.
    fn superclasses(&mut self, node: Node<'t>, inside: Place) -> (Vec<Base>, Option<String>) {
        let (mut bases, mut metaclass) = (Vec::new(), None);
        let Some(arguments) = node.child_by_field_name("superclasses") else {
            return (bases, metaclass);
        };
        let mut cursor = arguments.walk();
        for argument in arguments.named_children(&mut cursor) {
            let text = self.text(argument);
            if argument.kind() != "keyword_argument" {
                bases.extend(base_of(text));
            } else if text.starts_with("metaclass") && !text.ends_with("ABCMeta") {
                metaclass = Some(format!("`{}` may register it", short(text)));
            }
        }
        self.open_children(arguments, inside);
        (bases, metaclass)
    }

    /// Python runs `__enter__` and the like. A test runner finds tests by their names. Classes in
    /// tests often extend a runner of their own, so all of them count as found.
    fn is_implicit(&self, name: &str, kind: Kind, place: Place) -> bool {
        let special = name.len() > 2 && name.starts_with('_') && name.ends_with('_');
        let outer = place.by.is_none();
        special
            || (outer && name == "main")
            || self.file.is_test && (kind != Kind::Function || outer && name.starts_with("test"))
    }

    /// Functions that a well-known tool finds by their names.
    fn called_by_a_tool(&self, name: &str, place: Place) -> Option<String> {
        if self.is_a_benchmark(name) {
            return Some("asv may call it by its name".to_string());
        }
        if place.by.is_some() && FILE_METHODS.contains(&name) {
            return Some("code that takes a file may call it".to_string());
        }
        if place.by.is_some() {
            return PYTHON_HOOKS
                .contains(&name)
                .then(|| "Python may call it by its name".to_string());
        }
        let module = self.file.module.as_str();
        let tool = TOOLS.iter().find(|tool| tool.names.fit(name, module))?.tool;
        Some(format!("{tool} may call it by its name"))
    }

    /// `_test_input` with examples in its docstring: `doctest` runs them.
    fn is_a_doctest(&self, name: &str, function: Node<'t>) -> Option<String> {
        let body = function.child_by_field_name("body")?;
        let text = self.text(body.named_child(0)?);
        (name.trim_start_matches('_').starts_with("test") && text.contains(">>> "))
            .then(|| "`doctest` runs the examples in it".to_string())
    }

    fn is_a_benchmark(&self, name: &str) -> bool {
        let mut folders = self.file.path.iter().rev().skip(1);
        ["time_", "timeraw_", "mem_", "peakmem_", "track_"]
            .iter()
            .any(|kind| name.starts_with(kind))
            && folders.any(|folder| folder == "benchmarks" || folder == "benchmark")
    }

    /// `for name, item in globals().items()` finds every definition of the file, and
    /// `locals()[name]` every function inside a function.
    fn found_by_the_file(&self, place: Place) -> Option<String> {
        let ways = match place.by.map(|by| self.file.definitions[by].kind) {
            None => WALKS,
            Some(Kind::Class) => return None,
            Some(_) => &["locals()"],
        };
        let way = ways.iter().find(|way| self.source.contains(*way))?;
        Some(format!("the file looks it up with `{way}`"))
    }

    /// Its own project no longer uses it. It is there for others.
    fn is_deprecated(&self, node: Node<'_>, is_class: bool) -> Option<String> {
        let text = self.text(node);
        // A class can hold one deprecated method. Its first lines speak for the whole class.
        let text = if is_class {
            text.split("def ").next().unwrap_or(text)
        } else {
            text
        };
        let found = ["deprecated", "Deprecated", "DeprecationWarning"]
            .iter()
            .any(|word| text.contains(word));
        found.then(|| "it is deprecated, so other projects may still use it".to_string())
    }

    /// `import a.b` uses no definition by itself.
    fn import(&mut self, node: Node<'t>) {
        let mut cursor = node.walk();
        for child in node.children_by_field_name("name", &mut cursor) {
            let name = child.child_by_field_name("name").unwrap_or(child);
            self.note_modules(self.text(name), None);
            let alias = child.child_by_field_name("alias").unwrap_or(name);
            if let Some(module) = last_part(self.text(name)) {
                self.modules.insert(self.text(alias).to_string(), module);
            }
        }
    }

    /// Note each module on the path `a.b.c`, and `name`, which can be a module too.
    fn note_modules(&mut self, path: &str, name: Option<&str>) {
        // `from .. import name`: the dots do not name the folder. `import name` has none.
        let mut folder = if path.starts_with('.') { "*" } else { "" };
        for part in path.split('.').chain(name).map(str::trim) {
            if !part.is_empty() {
                self.strings.modules.push(format!("{folder}.{part}"));
            }
            folder = if part.is_empty() { "*" } else { part };
        }
    }

    fn import_from(&mut self, node: Node<'t>) {
        let module = node
            .child_by_field_name("module_name")
            .map(|n| self.text(n));
        let path = module.unwrap_or_default();
        let module = module.and_then(last_part);
        let reexports = self
            .file
            .path
            .file_name()
            .is_some_and(|name| name == "__init__.py");
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "wildcard_import" {
                self.file.star_import = true;
                if reexports {
                    self.file.export_modules.extend(module.clone());
                }
            }
        }
        let mut cursor = node.walk();
        for child in node.children_by_field_name("name", &mut cursor) {
            let name = child.child_by_field_name("name").unwrap_or(child);
            let alias = child.child_by_field_name("alias").unwrap_or(name);
            let (name, alias) = (self.text(name).to_string(), self.text(alias).to_string());
            self.note_modules(path, Some(&name));
            if reexports {
                self.file.exports.push(Target::Name(alias.clone()));
                if module.is_none() || module.as_ref() == Some(&self.file.module) {
                    // `from . import json` offers all of the module `json`.
                    self.file.export_modules.push(name.clone());
                }
            }
            let module = module.clone();
            let imports = self.file.imports.entry(alias).or_default();
            imports.push(Import { module, name });
        }
    }

    /// Nothing but `raise NotImplementedError`, after a docstring perhaps.
    fn is_unwritten(&self, function: Node<'t>) -> bool {
        let Some(body) = function.child_by_field_name("body") else {
            return false;
        };
        let mut cursor = body.walk();
        let mut rest = body.named_children(&mut cursor).filter(|line| {
            let first = line.named_child(0).map(|n| n.kind());
            line.kind() != "comment" && first != Some("string")
        });
        let raises = |line: Node| self.text(line).starts_with("raise NotImplementedError");
        rest.next().is_some_and(raises) && rest.next().is_none()
    }

    fn assign(&mut self, node: Node<'t>, place: Place) {
        let left = node.child_by_field_name("left");
        if left.is_some_and(|left| self.text(left) == "__all__") {
            self.public_names(node);
            // `__all__ = (*names_of(module),)`
            self.open_field(node, "right", place);
            return;
        }
        let called = node
            .child_by_field_name("right")
            .is_some_and(|n| n.kind() == "call");
        if let Some(left) = left.filter(|left| called && left.kind() == "identifier") {
            self.file.replaced.insert(self.text(left).to_string());
        }
        // `name = value` sets a new name, it does not use the old one.
        if let Some(left) = left.filter(|left| left.kind() != "identifier") {
            self.open.push((left, place));
        }
        self.open_field(node, "type", place);
        self.open_field(node, "right", place);
    }

    /// The strings below `node` are names that the file lists as public.
    fn public_names(&mut self, node: Node<'t>) {
        let mut open = vec![node];
        while let Some(node) = open.pop() {
            if node.kind() == "string_content" {
                let name = self.text(node).to_string();
                self.file.exports.push(Target::Name(name));
            }
            let mut cursor = node.walk();
            open.extend(node.named_children(&mut cursor));
        }
    }

    fn call(&mut self, node: Node<'t>, place: Place) {
        let function = node.child_by_field_name("function").map(|n| self.text(n));
        if function.is_some_and(|name| name.starts_with("__all__.")) {
            self.public_names(node);
        } else if matches!(function, Some("cast" | "TypeVar" | "typing.cast")) {
            self.open_children(node, place.for_a_type());
        } else {
            match function.map(|name| name.trim_start_matches("inspect.")) {
                Some("getattr") => self.note_picked_method(node, place),
                Some("dir" | "vars" | "getmembers") => self.note_taken_module(node),
                _ => {}
            }
            self.open_children(node, place);
        }
    }

    /// `getattr(self, method + "_txt")`
    fn note_picked_method(&mut self, call: Node<'t>, place: Place) {
        let Some(arguments) = call.child_by_field_name("arguments") else {
            return;
        };
        let object = arguments.named_child(0).map(|object| self.text(object));
        let name = arguments.named_child(1);
        let is_computed =
            name.is_some_and(|name| name.kind() != "string" || self.text(name).contains('{'));
        let is_own = matches!(object, Some("self" | "cls"));
        if !is_computed {
            return;
        }
        let line = call.start_position().row + 1;
        // `getattr(self, "visit_" + kind)` can only be a method with this beginning.
        let beginning = name.and_then(|name| beginning_of_a_name(self.text(name)));
        if let Some(beginning) = beginning.filter(|_| is_own) {
            self.strings.prefixes.push((beginning.to_string(), line));
            return;
        }
        if !is_own {
            self.strings.takes_by_name.get_or_insert(line);
            self.note_taken_module(call);
            return;
        }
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

    /// `getattr(filters, name)`, `getmembers(commands)`
    fn note_taken_module(&mut self, call: Node<'t>) {
        let arguments = call.child_by_field_name("arguments");
        if let Some(object) = arguments.and_then(|arguments| arguments.named_child(0)) {
            let line = call.start_position().row + 1;
            let object = self.text(object).to_string();
            self.strings.taken_modules.push((object, line));
        }
    }

    /// The imports can stand below the code that uses them, so this comes last.
    fn name_taken_modules(&mut self) {
        let taken = std::mem::take(&mut self.strings.taken_modules);
        for (object, line) in taken {
            let imports = self.file.imports.get(&object).into_iter().flatten();
            let names = imports.map(|import| import.name.clone());
            let names = names.chain(self.modules.get(&object).cloned());
            let names: Vec<_> = names.map(|name| (name, line)).collect();
            self.strings.taken_modules.extend(names);
        }
    }

    fn string(&mut self, node: Node<'t>, place: Place) {
        // `"visit_" + kind`
        let joined = node
            .parent()
            .is_some_and(|parent| parent.kind() == "binary_operator");
        let mut cursor = node.walk();
        let parts: Vec<Node<'t>> = node.named_children(&mut cursor).collect();
        let is_value = |i: usize| parts.get(i).is_some_and(|n| n.kind() == "interpolation");
        for (i, part) in parts.iter().enumerate() {
            match part.kind() {
                "interpolation" => self.open.push((*part, place)),
                "string_content" if place.in_type => self.names_in_a_type(*part, place),
                "string_content" => {
                    let around = [i.wrapping_sub(1), i + 1].map(|i| joined || is_value(i));
                    self.text_in_a_string(node, self.text(*part), around);
                }
                _ => {}
            }
        }
    }

    /// `around`: a value stands before the text, and behind it.
    fn text_in_a_string(&mut self, string: Node<'t>, text: &str, [before, after]: [bool; 2]) {
        let line = string.start_position().row + 1;
        self.names_in(text, line);
        // `getattr(self, f"_{name}")`
        if text == "_" && !before && after && self.is_looked_up(string) {
            self.strings.prefixes.push((text.to_string(), line));
        }
        self.part_of_a_name(text, before, after, line);
    }

    /// `"Text"` as a type is the class `Text`.
    fn names_in_a_type(&mut self, text: Node<'t>, place: Place) {
        for name in words(self.text(text)).map(str::to_string) {
            self.refer(Target::Name(name.clone()), place);
            self.refer(Target::Member(name), place);
        }
    }

    /// A string such as `"name"` or `"package.module:name"`.
    fn names_in(&mut self, text: &str, line: usize) {
        // `__name__ + ".worker_main"`
        let text = text.strip_prefix('.').unwrap_or(text);
        if !text.split(['.', ':']).all(is_name) {
            if !self.file.is_test && text.contains(|c: char| c.is_whitespace() || c == '(') {
                self.strings.texts.push((text.to_string(), line));
            }
            return;
        }
        for name in text.split(['.', ':']).map(str::to_string) {
            if self.file.is_test {
                // `mock.patch("package.module.name")`
                self.refer(Target::Member(name), Place::default());
            } else {
                self.strings.names.push((name, line));
            }
        }
    }

    /// An argument of `getattr`, `hasattr` or `get`.
    fn is_looked_up(&self, string: Node<'_>) -> bool {
        let call = string
            .parent()
            .and_then(|arguments| arguments.prev_named_sibling());
        let name = call.map(|call| call.child_by_field_name("attribute").unwrap_or(call));
        name.is_some_and(|name| matches!(self.text(name), "get" | "getattr" | "hasattr"))
    }

    /// `after` and `before`: a value stands before or behind this text in the same string.
    fn part_of_a_name(&mut self, text: &str, after: bool, before: bool, line: usize) {
        if !self.looks_up_names {
            return;
        }
        let cut = ["%s", "{}", "{0}"]
            .iter()
            .find_map(|gap| text.split_once(gap));
        if let Some((first, last)) = cut {
            self.part_of_a_name(first, after, true, line);
            self.part_of_a_name(last, true, before, line);
            return;
        }
        let fits = |part: &str| part.len() > 1 && is_name(part);
        let first = text.rsplit(['.', ':']).next().unwrap_or(text);
        if before && first.ends_with('_') && fits(first) {
            self.strings.prefixes.push((first.to_string(), line));
        }
        if after && text.starts_with('_') && fits(text) {
            self.strings.suffixes.push((text.to_string(), line));
        }
    }

    /// `# type: Name`, the way to give a type before Python 3.5.
    fn comment(&mut self, node: Node<'t>, place: Place) {
        let text = self.text(node).trim_start_matches('#').trim_start();
        if let Some(types) = text.strip_prefix("type:") {
            for name in words(types).map(str::to_string) {
                self.refer(Target::Name(name), place);
            }
        }
    }
}

/// `"visit_" + kind` or `f"visit_{kind}"`: the part of the name that the code tells.
fn beginning_of_a_name(text: &str) -> Option<&str> {
    let text = text.strip_prefix('f').unwrap_or(text);
    let start = text.strip_prefix(['"', '\''])?;
    let end = start.find(|c: char| !c.is_alphanumeric() && c != '_');
    let beginning = start.get(..end.unwrap_or(start.len()))?;
    let tells = beginning.len() > 1 && beginning.contains(char::is_alphabetic);
    (tells && !text.contains('%') && !text.contains(".format")).then_some(beginning)
}

/// A text at the start of a function, or a string that stands alone.
fn is_only_a_string(node: Node<'_>) -> bool {
    node.named_child_count() == 1
        && node
            .named_child(0)
            .is_some_and(|child| matches!(child.kind(), "string" | "concatenated_string"))
}

fn line_with(source: &str, any_of: &[&str]) -> Option<usize> {
    let found = |line: &str| any_of.iter().any(|text| line.contains(text));
    source.lines().position(found).map(|line| line + 1)
}

fn is_plain(decorator: &str) -> bool {
    let name = decorator.split('(').next().unwrap_or(decorator).trim();
    let last = name.rsplit('.').next().unwrap_or(name);
    PLAIN_DECORATORS.contains(&last)
}

fn is_plain_base(name: &str) -> bool {
    // An exception class: `raise` needs its name.
    PLAIN_BASES.contains(&name) || name.ends_with("Error") || name.ends_with("Exception")
}

/// `module.Base[T]` is `Base`. Something else, such as a call, has no name here.
fn base_of(text: &str) -> Option<Base> {
    let name = text.split(['[', '(']).next()?.trim();
    let module = name.rsplit_once('.').and_then(|(path, _)| last_part(path));
    let name = last_part(name)?;
    Some(Base {
        plain: is_plain_base(&name),
        module,
        name,
    })
}

fn last_part(path: &str) -> Option<String> {
    let last = path.rsplit('.').next()?.trim();
    is_name(last).then(|| last.to_string())
}

fn short(text: &str) -> &str {
    text.split(['(', '\n']).next().unwrap_or(text).trim()
}

pub(super) fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| is_name(word))
}
