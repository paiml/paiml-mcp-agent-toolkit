// --- File extract types and functions for `pmat extract --list` ---

/// Rich file-level extraction result with imports, test boundaries, and per-item visibility.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FileExtract {
    pub file: String,
    pub language: String,
    pub imports: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cfg_test_line: Option<usize>,
    pub items: Vec<ExtractedItem>,
    /// First and last line of each part the parser could not read; its items are missing
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable_lines: Vec<[usize; 2]>,
}

/// A single extracted item with visibility metadata.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ExtractedItem {
    pub name: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub start_line: usize,
    pub end_line: usize,
    pub lines: usize,
    pub visibility: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ExtractedItem>,
}

/// The chunks of a file, and with `has_classes` also the members of its classes.
fn chunks_of(
    root: Node,
    source: &str,
    language: Language,
    has_classes: bool,
) -> Vec<CodeChunk> {
    // Reuse existing extract functions (same module, no double parse)
    let mut chunks = Vec::new();
    match language {
        #[cfg(feature = "rust-ast")]
        Language::Rust => extract_rust_items(root, source, &mut chunks),
        #[cfg(feature = "typescript-ast")]
        Language::TypeScript => extract_typescript_items(root, source, &mut chunks),
        #[cfg(feature = "python-ast")]
        Language::Python => extract_python_items(root, source, &mut chunks),
        #[cfg(feature = "c-ast")]
        Language::C => extract_c_items(root, source, &mut chunks),
        #[cfg(feature = "c-ast")]
        Language::Cpp => extract_cpp_items(root, source, &mut chunks),
        Language::Go => extract_go_items(root, source, &mut chunks),
        Language::Lua => extract_lua_items(root, source, &mut chunks),
        #[allow(unreachable_patterns)]
        _ => {}
    }
    if has_classes {
        extract_class_members(root, "", false, "", source, &mut chunks);
    }
    chunks
}

/// A module that begins at a `#[cfg(test)]`, or on the line after it, is a test module.
fn item_type(chunk: &CodeChunk, cfg_test_line: Option<usize>) -> String {
    let is_test = cfg_test_line.is_some_and(|at| (at..=at + 1).contains(&chunk.start_line));
    match chunk.chunk_type {
        ChunkType::Module if is_test => ChunkType::TestModule.as_str().to_string(),
        ref other => other.as_str().to_string(),
    }
}

/// Extract rich file details: imports, test boundaries, and items with visibility.
///
/// Single-parse approach: parses once, then collects imports, cfg_test boundary,
/// chunks, and visibility from the same AST.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn extract_file_details(
    path: &str,
    source: &str,
    language: Language,
) -> Result<FileExtract, String> {
    if source.trim().is_empty() {
        return Ok(FileExtract {
            file: path.to_string(),
            language: language.as_str().to_string(),
            imports: Vec::new(),
            cfg_test_line: None,
            items: Vec::new(),
            unreadable_lines: Vec::new(),
        });
    }

    let tree = parse_for_language(source, language)?;
    let root = tree.root_node();

    let imports = collect_imports(root, source, language);
    let cfg_test_line = if language == Language::Rust {
        find_cfg_test_line(root, source)
    } else {
        None
    };

    let has_classes = matches!(language, Language::Python | Language::TypeScript);
    let chunks = chunks_of(root, source, language, has_classes);
    let mut unreadable_lines = Vec::new();
    collect_unreadable_lines(root, &mut unreadable_lines);

    let visibility_map = collect_visibility(root, source, language);

    let mut flat_items: Vec<ExtractedItem> = chunks
        .into_iter()
        .filter(|c| c.chunk_type != ChunkType::File)
        .map(|c| {
            let vis = visibility_map
                .get(&c.start_line)
                .cloned()
                .unwrap_or_default();
            let item_type = item_type(&c, cfg_test_line);
            // The class is the parent of the item here, and not a part of the name.
            let name = match c.chunk_name.rsplit_once("::") {
                Some((_, name)) if has_classes => name.to_string(),
                _ => c.chunk_name,
            };
            ExtractedItem {
                name,
                item_type,
                start_line: c.start_line,
                end_line: c.end_line,
                lines: c.end_line.saturating_sub(c.start_line) + 1,
                visibility: vis,
                children: Vec::new(),
            }
        })
        .collect();

    flat_items.sort_by_key(|i| (i.start_line, std::cmp::Reverse(i.end_line)));
    let items = nest_children(flat_items, has_classes);

    Ok(FileExtract {
        file: path.to_string(),
        language: language.as_str().to_string(),
        imports,
        cfg_test_line,
        items,
        unreadable_lines,
    })
}

/// Whether the value of a field is a function: `go = () => 1`.
fn holds_function(field: Node) -> bool {
    let value = field.child_by_field_name("value");
    value.is_some_and(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
}

/// The names of the classes around the children of `node`: `Outer::Inner::`.
fn class_path(node: Node, class: &str, source: &str) -> String {
    match (node.kind(), node.child_by_field_name("name")) {
        ("class_definition" | "class_declaration" | "abstract_class_declaration", Some(name)) => {
            format!("{class}{}::", &source[name.byte_range()])
        }
        _ => class.to_string(),
    }
}

/// What a member of a class is, and its language.
fn member_kind(node: Node) -> Option<(ChunkType, &'static str)> {
    let (chunk_type, language) = match node.kind() {
        "function_definition" => (ChunkType::Function, "python"),
        "class_definition" => (ChunkType::Class, "python"),
        "method_definition" | "public_field_definition" => (ChunkType::Function, "typescript"),
        _ => return None,
    };
    let is_function = node.kind() != "public_field_definition" || holds_function(node);
    is_function.then_some((chunk_type, language))
}

/// The methods and inner classes of classes, as `Class::method`. The functions above keep a class in one
/// piece, so `extract --list` and `query` had none of them (GH-2739, GH-2754).
fn extract_class_members(
    node: Node,
    parent: &str,
    in_class: bool,
    class: &str,
    source: &str,
    chunks: &mut Vec<CodeChunk>,
) {
    let found = member_kind(node).filter(|_| in_class);
    if let Some(((chunk_type, language), name)) = found.zip(node.child_by_field_name("name")) {
        let name = format!("{class}{}", &source[name.byte_range()]);
        let content = source[node.byte_range()].to_string();
        push_chunk(chunks, chunk_type, name, language, node, content);
    }
    let class = &class_path(node, class, source);
    let members = match node.kind() {
        "class_body" => true,
        "block" => parent == "class_definition",
        "decorated_definition" => in_class,
        _ => false,
    };
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        extract_class_members(child, node.kind(), members, class, source, chunks);
    }
}

/// The lines of the outermost nodes that are syntax errors for the parser.
fn collect_unreadable_lines(node: Node, lines: &mut Vec<[usize; 2]>) {
    if node.is_error() || node.is_missing() {
        let part = [node.start_position().row + 1, node.end_position().row + 1];
        if lines.last() != Some(&part) {
            lines.push(part);
        }
    } else if node.has_error() {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_unreadable_lines(child, lines);
        }
    }
}

fn holds_items(item: &ExtractedItem, has_classes: bool) -> bool {
    match item.item_type.as_str() {
        "module" | "test_module" => true,
        "class" => has_classes,
        _ => false,
    }
}

/// Put each item into the innermost module around it, or class if `has_classes`.
///
/// `flat_items` are sorted by their first line, the longest first.
fn nest_children(flat_items: Vec<ExtractedItem>, has_classes: bool) -> Vec<ExtractedItem> {
    fn add(item: ExtractedItem, open: &mut [ExtractedItem], top: &mut Vec<ExtractedItem>) {
        open.last_mut().map_or(top, |parent| &mut parent.children).push(item);
    }
    let (mut top, mut open) = (Vec::new(), Vec::<ExtractedItem>::new());
    for item in flat_items {
        while let Some(done) = open.pop_if(|parent| item.end_line > parent.end_line) {
            add(done, &mut open, &mut top);
        }
        if holds_items(&item, has_classes) {
            open.push(item);
        } else {
            add(item, &mut open, &mut top);
        }
    }
    while let Some(done) = open.pop() {
        add(done, &mut open, &mut top);
    }
    top
}

/// Route to the correct language parser.
fn parse_for_language(source: &str, language: Language) -> Result<Tree, String> {
    match language {
        #[cfg(feature = "rust-ast")]
        Language::Rust => parse_rust(source),
        #[cfg(feature = "typescript-ast")]
        Language::TypeScript => parse_typescript(source),
        #[cfg(feature = "python-ast")]
        Language::Python => parse_python(source),
        #[cfg(feature = "c-ast")]
        Language::C => parse_c(source),
        #[cfg(feature = "c-ast")]
        Language::Cpp => parse_cpp(source),
        Language::Go => parse_go(source),
        Language::Lua => parse_lua(source),
        #[allow(unreachable_patterns)]
        _ => Err(format!("language {:?} not enabled", language.as_str())),
    }
}

/// Collect top-level import statements from the AST root.
fn collect_imports(root: Node, source: &str, language: Language) -> Vec<String> {
    let import_kinds: &[&str] = match language {
        Language::Rust => &["use_declaration", "extern_crate_declaration"],
        Language::Python => &["import_statement", "import_from_statement"],
        Language::TypeScript => &["import_statement"],
        Language::Go => &["import_declaration"],
        Language::C | Language::Cpp => &["preproc_include"],
        Language::Lua
        | Language::Ptx
        | Language::Lean
        | Language::Rattle
        | Language::Antt => return Vec::new(),
    };

    let mut imports = Vec::new();
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if import_kinds.contains(&child.kind()) {
            let text = source[child.byte_range()].trim().to_string();
            if !text.is_empty() {
                imports.push(text);
            }
        }
    }
    imports
}

/// Find the line where `#[cfg(test)]` appears (Rust only).
/// Returns the 1-indexed line of the attribute, which marks the start of test code.
fn find_cfg_test_line(root: Node, source: &str) -> Option<usize> {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "attribute_item" {
            let text = &source[child.byte_range()];
            if text.contains("cfg(test)") {
                return Some(child.start_position().row + 1);
            }
        }
    }
    None
}

/// Collect visibility per item start_line.
fn collect_visibility(root: Node, source: &str, language: Language) -> HashMap<usize, String> {
    let mut map = HashMap::new();
    match language {
        Language::Rust => collect_rust_visibility(root, source, &mut map),
        Language::Go => collect_go_visibility(root, source, &mut map),
        Language::TypeScript => collect_ts_visibility(root, source, &mut map, false),
        _ => {}
    }
    map
}

/// Find visibility_modifier child node (it's a child kind, not a named field).
fn find_visibility_modifier<'a>(node: Node<'a>) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    let result = node
        .children(&mut cursor)
        .find(|child| child.kind() == "visibility_modifier");
    result
}

/// Walk Rust AST mirroring extract_rust_items to collect visibility per start_line.
fn collect_rust_visibility(node: Node, source: &str, map: &mut HashMap<usize, String>) {
    let is_container = matches!(node.kind(), "impl_item" | "mod_item" | "trait_item");

    if rust_node_to_chunk(node.kind()).is_some() {
        let line = node.start_position().row + 1;
        let vis = if let Some(vis_node) = find_visibility_modifier(node) {
            source[vis_node.byte_range()].to_string()
        } else {
            String::new()
        };
        map.insert(line, vis);

        if !is_container {
            return;
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_rust_visibility(child, source, map);
    }
}

/// Walk Go AST to determine exported (uppercase) vs unexported visibility.
fn collect_go_visibility(node: Node, source: &str, map: &mut HashMap<usize, String>) {
    match node.kind() {
        "function_declaration" | "method_declaration" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = &source[name_node.byte_range()];
                let line = node.start_position().row + 1;
                let vis = if name.starts_with(|c: char| c.is_uppercase()) {
                    "pub".to_string()
                } else {
                    String::new()
                };
                map.insert(line, vis);
            }
            return;
        }
        "type_declaration" => {
            if let Some(name) = extract_go_type_name(node, source) {
                let line = node.start_position().row + 1;
                let vis = if name.starts_with(|c: char| c.is_uppercase()) {
                    "pub".to_string()
                } else {
                    String::new()
                };
                map.insert(line, vis);
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_go_visibility(child, source, map);
    }
}

/// Walk TypeScript AST to detect `export` visibility.
fn collect_ts_visibility(
    node: Node,
    source: &str,
    map: &mut HashMap<usize, String>,
    exported: bool,
) {
    let is_export = node.kind() == "export_statement";
    let currently_exported = exported || is_export;

    match node.kind() {
        "function_declaration"
        | "generator_function_declaration"
        | "class_declaration"
        | "abstract_class_declaration"
        | "interface_declaration"
            if currently_exported => {
                let line = node.start_position().row + 1;
                map.insert(line, "export".to_string());
            }
        "lexical_declaration" | "variable_declaration" => {
            // Arrow function chunks use variable_declarator's start_line
            let mut inner = node.walk();
            for child in node.children(&mut inner) {
                if child.kind() == "variable_declarator" && currently_exported {
                    let line = child.start_position().row + 1;
                    map.insert(line, "export".to_string());
                }
            }
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_ts_visibility(child, source, map, currently_exported);
    }
}
