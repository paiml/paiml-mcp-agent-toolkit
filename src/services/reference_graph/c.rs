//! Reads one C or C++ file into definitions and references.
//!
//! Macros can hide half of a file from the parser. So every name counts as used, unless the tree
//! says that it stands in a declaration.

use super::mentions::{is_name, words};
use super::project::Strings;
use super::{Base, Definition, Kind, Reference, SourceFile, Target};
use tree_sitter::{Node, Parser, Tree};

/// Functions that the system, a runtime or the hardware calls.
const ENTRIES: &[&str] = &[
    "main",
    "wmain",
    "WinMain",
    "wWinMain",
    "DllMain",
    "_start",
    "LLVMFuzzerTestOneInput",
    "LLVMFuzzerInitialize",
    "LLVMFuzzerCustomMutator",
];

/// The beginnings of the names that another program looks for in a library.
const LOADED: &[&str] = &[
    "Java_", "JNI_", "PyInit_", "luaopen_", "Init_", "R_init_", "napi_", "erl_", "nif_",
];

const CLASSES: &[&str] = &["class_specifier", "struct_specifier", "union_specifier"];

/// Nodes that are a name, in both languages
const NAMES: &[&str] = &[
    "identifier",
    "type_identifier",
    "namespace_identifier",
    "statement_identifier",
];

/// Attributes that keep a function which no code calls.
const KEPT: &[&str] = &[
    "constructor",
    "destructor",
    "used",
    "retain",
    "weak",
    "alias",
    "section",
    "interrupt",
    "signal",
    "naked",
    "visibility",
    "export_name",
    "externally_visible",
    "dllexport",
];

/// Parts of the macros that do the same.
const KEEPING_MACROS: &[&str] = &[
    "EXPORT",
    "API",
    "PUBLIC",
    "ENTRY",
    "EXTERN",
    "DLL",
    "KEEPALIVE",
    "USED",
    "WEAK",
    "ISR",
    "INTERRUPT",
    "IRQ",
    "SECTION",
    "CTOR",
    "SYSCALL",
    "WINAPI",
    "CALLBACK",
    "CDECL",
    "STDCALL",
    "VISIB",
];

/// Names that the standard library, or a language feature, calls on a type of the project.
const PROTOCOL: &[&str] = &[
    "begin",
    "end",
    "cbegin",
    "cend",
    "rbegin",
    "rend",
    "size",
    "data",
    "swap",
    "lock",
    "unlock",
    "try_lock",
    "lock_shared",
    "unlock_shared",
    "try_lock_shared",
    "push_back",
    "insert",
    "allocate",
    "deallocate",
    "construct",
    "destroy",
    "max_size",
    "select_on_container_copy_construction",
    "hash_value",
    "to_json",
    "from_json",
    "serialize",
    "save",
    "load",
    "parse",
    "format",
    "what",
    "get",
    "get_return_object",
    "initial_suspend",
    "final_suspend",
    "unhandled_exception",
    "return_void",
    "return_value",
    "yield_value",
    "await_ready",
    "await_suspend",
    "await_resume",
    "await_transform",
    "PrintTo",
    "AbslStringify",
    "AbslHashValue",
    "qHash",
    "tag_invoke",
];

/// Nodes with a name that they define, so it is no use of anything.
const DECLARATIONS: &[&str] = &["declaration", "field_declaration", "type_definition"];

/// Fill `file` from `source`. The caller has set the path, the module and `is_test`.
pub(super) fn read(source: &str, file: &mut SourceFile) -> Option<Strings> {
    let (tree, is_cpp) = parse(source, &file.path)?;
    let mut reader = Reader {
        source,
        file,
        is_cpp,
        strings: Strings::default(),
        open: vec![(tree.root_node(), Place::default())],
    };
    // A loop with its own stack: an expression can nest deeper than the stack of a thread.
    while let Some((node, place)) = reader.open.pop() {
        reader.visit(node, place);
    }
    reader.gobject_types();
    reader.macro_definitions();
    let mut strings = reader.strings;
    let first = file.definitions.iter().map(|d| d.line).min();
    let includes = &mut strings.headers.late_includes;
    includes.retain(|(_, line)| first.is_some_and(|first| first < *line));
    includes.sort_by_key(|(_, line)| *line);
    file.hides_names = true;
    file.sealed = true;
    Some(strings)
}

fn parse(source: &str, path: &std::path::Path) -> Option<(Tree, bool)> {
    match path.extension().and_then(|ending| ending.to_str()) {
        Some("c") => Some((parse_c(source)?, false)),
        Some("h") => parse_header(source),
        _ => Some((parse_cpp(source)?, true)),
    }
}

/// A header does not say whether it is C or C++, so the grammar with fewer errors reads it.
fn parse_header(source: &str) -> Option<(Tree, bool)> {
    let tree = parse_c(source)?;
    let other = match tree.root_node().has_error() {
        true => parse_cpp(source)?,
        false => return Some((tree, false)),
    };
    match errors(&other) < errors(&tree) {
        true => Some((other, true)),
        false => Some((tree, false)),
    }
}

fn parse_c(source: &str) -> Option<Tree> {
    parse_as(source, &tree_sitter_c::LANGUAGE.into())
}

#[cfg(feature = "cpp-ast")]
fn parse_cpp(source: &str) -> Option<Tree> {
    parse_as(
        &without_class_macros(source),
        &tree_sitter_cpp::LANGUAGE.into(),
    )
}

#[cfg(not(feature = "cpp-ast"))]
fn parse_cpp(source: &str) -> Option<Tree> {
    parse_as(source, &tree_sitter_c::LANGUAGE.into())
}

/// `class LIB_EXPORT Name {` without the macro, which the parser takes for the name. Blanks keep
/// every place in the text.
#[cfg(feature = "cpp-ast")]
fn without_class_macros(source: &str) -> String {
    let mut text = source.to_string();
    for keyword in ["class ", "struct "] {
        for (at, _) in source.match_indices(keyword) {
            let start = at + keyword.len();
            let Some((word, rest)) = source[start..].split_once(' ') else {
                continue;
            };
            let is_macro = word.len() > 2 && is_name(word) && word.to_uppercase() == word;
            if is_macro && rest.starts_with(|c: char| c.is_alphabetic()) {
                text.replace_range(start..start + word.len(), &" ".repeat(word.len()));
            }
        }
    }
    text
}

fn parse_as(source: &str, language: &tree_sitter::Language) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(language).ok()?;
    parser.parse(source, None)
}

fn errors(tree: &Tree) -> usize {
    let (mut open, mut found) = (vec![tree.root_node()], 0);
    while let Some(node) = open.pop() {
        found += usize::from(node.is_error() || node.is_missing());
        let mut cursor = node.walk();
        open.extend(node.children(&mut cursor).filter(Node::has_error));
    }
    found
}

/// What is around a node.
#[derive(Debug, Clone, Default)]
struct Place {
    by: Option<usize>,
    /// The class whose body it stands in.
    class: Option<String>,
    /// Inside of a function.
    in_body: bool,
    /// In a namespace without a name.
    hidden: bool,
    /// Below `#if 0`.
    off: bool,
}

struct Reader<'a, 't> {
    source: &'a str,
    file: &'a mut SourceFile,
    is_cpp: bool,
    strings: Strings,
    /// The nodes to read, each with what is around it.
    open: Vec<(Node<'t>, Place)>,
}

impl<'a, 't> Reader<'a, 't> {
    fn text(&self, node: Node<'_>) -> &'a str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    fn refer(&mut self, name: &str, by: Option<usize>) {
        let to = Target::Member(name.to_string());
        self.file.references.push(Reference { by, to });
    }

    fn refer_to_words(&mut self, text: &str, by: Option<usize>) {
        for word in words(text) {
            self.refer(word, by);
        }
    }

    fn open_children(&mut self, node: Node<'t>, place: &Place) {
        self.open_all_but(node, None, place);
    }

    fn open_all_but(&mut self, node: Node<'t>, left_out: Option<Node<'t>>, place: &Place) {
        let mut cursor = node.walk();
        let parts = node.named_children(&mut cursor);
        let parts = parts.filter(|part| Some(*part) != left_out);
        self.open.extend(parts.map(|part| (part, place.clone())));
    }

    fn visit(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "function_definition" => self.function(node, &place),
            "namespace_definition" => self.namespace(node, place),
            kind if CLASSES.contains(&kind) => self.class(node, place),
            kind if DECLARATIONS.contains(&kind) => self.declaration(node, &place),
            kind if kind.starts_with("preproc_") => self.directive(node, place),
            _ => self.visit_text(node, &place),
        }
    }

    fn directive(&mut self, node: Node<'t>, place: Place) {
        match node.kind() {
            "preproc_def" | "preproc_function_def" => {}
            "preproc_include" => self.include(node),
            "preproc_call" => self.refer_to_words(self.text(node), None),
            "preproc_if" => self.condition(node, place),
            _ => self.open_children(node, &place),
        }
    }

    /// Nodes in which every word can be a name
    fn visit_text(&mut self, node: Node<'t>, place: &Place) {
        match node.kind() {
            "ERROR" => {
                self.refer_to_words(self.text(node), None);
                self.open_children(node, place);
            }
            "gnu_asm_expression" | "attribute_specifier" | "ms_declspec_modifier" => {
                self.refer_to_words(self.text(node), place.by);
            }
            _ => self.visit_name(node, place),
        }
    }

    fn visit_name(&mut self, node: Node<'t>, place: &Place) {
        let kind = node.kind();
        // In C the last one is the field of a struct, and never a function.
        if NAMES.contains(&kind) || self.is_cpp && kind == "field_identifier" {
            return self.refer(self.text(node), place.by);
        }
        match kind {
            "field_identifier" => {}
            "string_literal" | "raw_string_literal" => self.string(node),
            _ => self.open_children(node, place),
        }
    }

    fn include(&mut self, node: Node<'t>) {
        let path = node.child_by_field_name("path").map(|path| self.text(path));
        let quoted = path.unwrap_or_default();
        let path = quoted.trim_matches(['"', '<', '>']).to_string();
        if quoted.starts_with('"') {
            let line = node.start_position().row + 1;
            let includes = &mut self.strings.headers.late_includes;
            includes.push((path.clone(), line));
        }
        self.strings.modules.push(path);
    }

    fn condition(&mut self, node: Node<'t>, place: Place) {
        let condition = node.child_by_field_name("condition");
        let is_off = condition.is_some_and(|condition| self.text(condition) == "0");
        let other = node.child_by_field_name("alternative");
        self.open.extend(other.map(|other| (other, place.clone())));
        let off = place.off || is_off;
        self.open_all_but(node, other, &Place { off, ..place });
    }

    /// Every `#define`, from the text: the parser gives up at a comment inside of a long one.
    fn macro_definitions(&mut self) {
        let source = self.source;
        let mut at = 0;
        for (i, line) in source.split_inclusive('\n').enumerate() {
            let directive = line.trim_start().strip_prefix('#').map(str::trim_start);
            let rest = directive.and_then(|text| text.strip_prefix("define"));
            if let Some(rest) = rest.filter(|rest| rest.starts_with([' ', '\t'])) {
                let start = at + line.len() - rest.len();
                self.macro_definition(continued(&source[start..]).trim_start(), i + 1);
            }
            at += line.len();
        }
    }

    /// Any word of its value can be a function, and `do_##name` is the beginning of one.
    fn macro_definition(&mut self, text: &str, line: usize) {
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        let (name, rest) = text.split_at(text.find(|c| !is_part(c)).unwrap_or(text.len()));
        let list = rest.strip_prefix('(').and_then(|rest| rest.split_once(')'));
        let (parameters, value) = list.unwrap_or(("", rest));
        self.refer_to_words(value, None);
        let parameters: Vec<&str> = words(parameters).collect();
        self.strings.headers.macros.push(name.to_string());
        let parts = pasted(value).into_iter();
        let parts = parts.filter(|(part, ..)| part.len() > 1 && !parameters.contains(part));
        for (part, before, after) in parts {
            let list = match (before, after) {
                (true, true) => &mut self.strings.headers.infixes,
                (true, false) => &mut self.strings.suffixes,
                (false, _) => &mut self.strings.prefixes,
            };
            list.push((part.to_string(), line));
        }
    }

    /// `G_DEFINE_TYPE(Name, name, parent)` of GLib calls `name_init` and `name_class_init`.
    fn gobject_types(&mut self) {
        for (at, _) in self.source.match_indices("G_DEFINE_") {
            let call = self.source[at..].split(')').next().unwrap_or_default();
            let Some(name) = call.split(',').nth(1).map(str::trim) else {
                continue;
            };
            for end in ["init", "class_init", "default_init", "class_finalize"] {
                self.refer(&format!("{name}_{end}"), None);
            }
        }
    }

    fn string(&mut self, node: Node<'t>) {
        let line = node.start_position().row + 1;
        let text = self.text(node).trim_matches(['"', 'L', 'R', 'u', '8', 'U']);
        if is_name(text) {
            self.strings.names.push((text.to_string(), line));
        }
    }

    fn namespace(&mut self, node: Node<'t>, place: Place) {
        let name = node.child_by_field_name("name");
        let hidden = place.hidden || name.is_none();
        if let Some(name) = name {
            let names = words(self.text(name)).map(str::to_string);
            self.strings.headers.namespaces.extend(names);
        }
        self.open_all_but(node, name, &Place { hidden, ..place });
    }

    fn class(&mut self, node: Node<'t>, place: Place) {
        let name = node.child_by_field_name("name");
        let Some(body) = node.child_by_field_name("body") else {
            return self.open_children(node, &place);
        };
        let name = name.map_or("", |name| last_name(self.text(name)));
        let mut cursor = node.walk();
        let mut parts = node.named_children(&mut cursor);
        let bases = parts.find(|part| part.kind() == "base_class_clause");
        let bases = bases.map_or(Vec::new(), |bases| bases_in(self.text(bases)));
        self.strings.headers.classes.push((name.to_string(), bases));
        self.open_all_but(node, Some(body), &place);
        let class = Some(name.to_string());
        self.open_children(body, &Place { class, ..place });
    }

    /// The name of a function that is only declared is no use of it.
    fn declaration(&mut self, node: Node<'t>, place: &Place) {
        let mut cursor = node.walk();
        let declarators: Vec<Node<'t>> = node
            .children_by_field_name("declarator", &mut cursor)
            .collect();
        for part in &declarators {
            self.declarator(*part, node, place);
        }
        let mut cursor = node.walk();
        let others = node.named_children(&mut cursor);
        let others = others.filter(|part| !declarators.contains(part));
        self.open.extend(others.map(|part| (part, place.clone())));
    }

    fn declarator(&mut self, part: Node<'t>, whole: Node<'t>, place: &Place) {
        let found = self.declared(part).filter(|_| !place.in_body);
        let Some((function, name)) = found else {
            let part = Some(part).filter(|part| !is_field(*part));
            return self.open.extend(part.map(|part| (part, place.clone())));
        };
        let text = self.text(name).to_string();
        let macros = keeping_macro(self.head(whole, name));
        let offered = macros.map(|word| (text.clone(), word.to_string()));
        self.strings.headers.offered.extend(offered);
        self.strings.headers.declared.push(text);
        self.around_name(function, place);
    }

    /// The parameters, `noexcept(is_quick())` and the type after `->`
    fn around_name(&mut self, function: Node<'t>, place: &Place) {
        let name = function.child_by_field_name("declarator");
        self.open_all_but(function, name, place);
    }

    /// The function declarator in `node`, and the name in it: `*name(int)`
    fn declared(&self, mut node: Node<'t>) -> Option<(Node<'t>, Node<'t>)> {
        let mut function = None;
        while !matches!(node.kind(), "identifier" | "field_identifier") {
            match node.kind() {
                "function_declarator" => function = Some(node),
                "pointer_declarator" if function.is_some() => return None,
                _ => {}
            }
            node = inner_declarator(node)?;
        }
        Some((function?, node))
    }

    fn function(&mut self, node: Node<'t>, place: &Place) {
        let inside = Place {
            in_body: true,
            ..place.clone()
        };
        let declarator = node.child_by_field_name("declarator");
        let found = declarator.and_then(|declarator| self.declared(declarator));
        let found = found.filter(|(_, name)| self.defines(node, *name, place));
        let Some((function, name)) = found else {
            // A constructor, an operator, or a macro such as `TEST(a, b) {}`
            return self.open_children(node, &inside);
        };
        let index = self.file.definitions.len();
        self.define(node, name, place);
        // Where the parser lost its way, the code can belong to another function.
        let by = (!node.has_error()).then_some(index);
        let inside = Place { by, ..inside };
        self.open_all_but(node, declarator, &inside);
        self.around_name(function, &inside);
    }

    fn defines(&self, node: Node<'t>, name: Node<'t>, place: &Place) -> bool {
        let is_macro = !self.text(name).contains(|c: char| c.is_lowercase());
        let has_type = node.child_by_field_name("type").is_some();
        let is_whole = node.child_by_field_name("body").is_some();
        !place.off && !is_macro && is_whole && (has_type || !self.is_cpp)
    }

    fn define(&mut self, node: Node<'t>, name_node: Node<'t>, place: &Place) {
        let name = self.text(name_node);
        let head = self.head(node, name_node);
        let class = place.class.clone().or_else(|| self.scope_of(name_node));
        let is_static = words(head).any(|word| word == "static");
        let is_header = is_header(&self.file.path);
        let public = class.is_some() || is_header || !is_static && !place.hidden;
        let is_test = self.file.is_test && name.to_lowercase().starts_with("test");
        self.file.definitions.push(Definition {
            kind: match class {
                Some(_) => Kind::Method,
                None => Kind::Function,
            },
            name: name.to_string(),
            line: node.start_position().row + 1,
            end_line: node.end_position().row + 1,
            parent: None,
            bases: class.map(class_as_base).into_iter().collect(),
            public,
            hook: hook(name, head, public),
            implicit: is_test || ENTRIES.contains(&name) || self.is_sketch_entry(name),
            picks_methods: None,
            unwritten: false,
        });
    }

    /// The Arduino library calls these two.
    fn is_sketch_entry(&self, name: &str) -> bool {
        matches!(name, "setup" | "loop") && self.file.path.extension().is_some_and(|e| e == "ino")
    }

    /// `A` in `void A::b() {}`
    fn scope_of(&self, name: Node<'t>) -> Option<String> {
        let above = std::iter::successors(name.parent(), Node::parent);
        let mut above = above.take_while(|node| node.kind() != "function_declarator");
        let scope = above.find_map(|node| node.child_by_field_name("scope"))?;
        Some(last_name(self.text(scope)).to_string())
    }

    /// The text before the name, with the line above it if that holds only a macro.
    fn head(&self, node: Node<'t>, name: Node<'t>) -> &'a str {
        let before = self.source.get(..node.start_byte()).unwrap_or_default();
        let line = before.rfind('\n').map_or(0, |at| at + 1);
        let above = before[..line].trim_end();
        let above = above.rfind('\n').map_or(0, |at| at + 1);
        let is_macro = |text: &str| {
            let word = text.trim().split('(').next().unwrap_or_default();
            is_name(word) && !word.contains(|c: char| c.is_lowercase())
        };
        let start = match before.get(above..line).is_some_and(is_macro) {
            true => above,
            false => line,
        };
        self.source
            .get(start..name.start_byte())
            .unwrap_or_default()
    }
}

/// The text up to the first line that does not end with a backslash
fn continued(text: &str) -> &str {
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        end += line.len();
        if !line.trim_end().ends_with('\\') {
            break;
        }
    }
    &text[..end]
}

/// The parts that `##` joins, and whether something stands before and behind each of them.
fn pasted(value: &str) -> Vec<(&str, bool, bool)> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let pieces: Vec<&str> = value.split("##").collect();
    let mut found = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        let (has_before, has_after) = (i > 0, i + 1 < pieces.len());
        let piece = piece.trim();
        let start = piece.len() - piece.trim_start_matches(is_part).len();
        if start == piece.len() {
            found.push((piece, has_before, has_after));
            continue;
        }
        if has_before {
            found.push((&piece[..start], true, false));
        }
        if has_after {
            found.push((&piece[piece.trim_end_matches(is_part).len()..], false, true));
        }
    }
    found.retain(|(_, before, after)| *before || *after);
    found
}

fn class_as_base(name: String) -> Base {
    Base {
        name,
        module: None,
        plain: false,
    }
}

pub(super) fn is_header(path: &std::path::Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    !matches!(
        ending,
        Some("c" | "cc" | "cpp" | "cxx" | "c++" | "cu" | "ino")
    )
}

/// A field, or a name for a type. It is no use of a function with the same name.
fn is_field(node: Node<'_>) -> bool {
    matches!(node.kind(), "field_identifier" | "type_identifier")
}

/// `b` in `a::b<int>`
fn last_name(text: &str) -> &str {
    let text = text.split('<').next().unwrap_or(text);
    text.rsplit("::").next().unwrap_or(text).trim()
}

/// The next node on the way from a declarator to its name
fn inner_declarator(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "function_declarator" => node.child_by_field_name("declarator"),
        "pointer_declarator" | "attributed_declarator" => {
            let inner = node.child_by_field_name("declarator");
            inner.or_else(|| node.named_child(0))
        }
        "reference_declarator" | "parenthesized_declarator" => {
            let mut cursor = node.walk();
            let mut parts = node.named_children(&mut cursor);
            parts.find(|part| part.kind() != "ms_call_modifier")
        }
        "qualified_identifier" | "template_function" | "template_method" => {
            node.child_by_field_name("name")
        }
        _ => None,
    }
}

/// `: public a::B<C>, private D`
fn bases_in(clause: &str) -> Vec<String> {
    let mut depth = 0_usize;
    let mut is_outside = |letter: char| {
        match letter {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ => return depth == 0,
        }
        false
    };
    let clause = clause.trim_start_matches(':');
    let names: String = clause
        .chars()
        .filter(|letter| is_outside(*letter))
        .collect();
    let names = names.split(',').filter_map(|part| words(part).last());
    names.map(str::to_string).collect()
}

/// A macro such as `LIB_EXPORT` before the name
fn keeping_macro(head: &str) -> Option<&str> {
    words(head).find(|word| {
        !word.contains(|c: char| c.is_lowercase())
            && KEEPING_MACROS.iter().any(|part| word.contains(part))
    })
}

/// Why something outside of the code may call a function although no code does.
fn hook(name: &str, head: &str, public: bool) -> Option<String> {
    // `DESTRUCTOR` stands for the attribute in many projects.
    let is_kept = |word: &&str| KEPT.contains(&word.trim_matches('_').to_lowercase().as_str());
    let kept = words(head).find(is_kept);
    if let Some(attribute) = kept {
        return Some(format!("its attribute `{attribute}` keeps it"));
    }
    if !public {
        return None;
    }
    if let Some(word) = keeping_macro(head) {
        return Some(format!("`{word}` may offer it to other code"));
    }
    if PROTOCOL.contains(&name) {
        return Some("a library may call it by this name".to_string());
    }
    if LOADED.iter().any(|start| name.starts_with(start)) {
        return Some("another program loads it by its name".to_string());
    }
    // C keeps these names for itself.
    let is_reserved = name.starts_with('_');
    is_reserved.then(|| "the compiler or the C library may ask for this name".to_string())
}
