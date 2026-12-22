/// Extract chunks from Go code
fn chunk_go_file(source: &str) -> Result<Vec<CodeChunk>, String> {
    let tree = parse_go(source)?;
    let root = tree.root_node();
    let mut chunks = Vec::new();

    extract_go_items(root, source, &mut chunks);

    Ok(chunks)
}

/// Parse Go source code
#[cfg(feature = "go-ast")]
fn parse_go(source: &str) -> Result<Tree, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .map_err(|e| format!("Failed to set Go language: {e}"))?;
    parser
        .parse(source, None)
        .ok_or_else(|| "Failed to parse Go source".to_string())
}

#[cfg(not(feature = "go-ast"))]
fn parse_go(_source: &str) -> Result<Tree, String> {
    Err("go-ast feature is disabled".to_string())
}

/// Extract a Go type name from the first type_spec child of a type_declaration
fn extract_go_type_name(node: Node, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "type_spec" {
            if let Some(name_node) = child.child_by_field_name("name") {
                return Some(source[name_node.byte_range()].to_string());
            }
        }
    }
    None
}

/// Extract items from Go AST
fn extract_go_items(node: Node, source: &str, chunks: &mut Vec<CodeChunk>) {
    match node.kind() {
        "function_declaration" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = source[name_node.byte_range()].to_string();
                let start_byte = find_doc_comment_start(node, source);
                let content = source
                    .get(start_byte..node.end_byte())
                    .unwrap_or_default()
                    .to_string();
                push_chunk(chunks, ChunkType::Function, name, "go", node, content);
            }
            return; // Don't recurse into function body
        }
        "method_declaration" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = source[name_node.byte_range()].to_string();
                let content = source[node.byte_range()].to_string();
                push_chunk(chunks, ChunkType::Function, name, "go", node, content);
            }
            return; // Don't recurse into method body
        }
        "type_declaration" => {
            if let Some(name) = extract_go_type_name(node, source) {
                let start_byte = find_doc_comment_start(node, source);
                let content = source
                    .get(start_byte..node.end_byte())
                    .unwrap_or_default()
                    .to_string();
                push_chunk(chunks, ChunkType::Class, name, "go", node, content);
            }
            return; // Don't recurse into type declaration children
        }
        _ => {}
    }

    // Recursively process children
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        extract_go_items(child, source, chunks);
    }
}

/// Extract chunks from Lua code
fn chunk_lua_file(source: &str) -> Result<Vec<CodeChunk>, String> {
    let tree = parse_lua(source)?;
    let root = tree.root_node();
    let mut chunks = Vec::new();

    extract_lua_items(root, source, &mut chunks);

    Ok(chunks)
}

/// Parse Lua source code
#[cfg(feature = "lua-ast")]
fn parse_lua(source: &str) -> Result<Tree, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_lua::LANGUAGE.into())
        .map_err(|e| format!("Failed to set Lua language: {e}"))?;
    parser
        .parse(source, None)
        .ok_or_else(|| "Failed to parse Lua source".to_string())
}

#[cfg(not(feature = "lua-ast"))]
fn parse_lua(_source: &str) -> Result<Tree, String> {
    Err("lua-ast feature is disabled".to_string())
}

/// Extract items from Lua AST
fn extract_lua_items(node: Node, source: &str, chunks: &mut Vec<CodeChunk>) {
    // function_declaration: `function foo()` or `function M.foo()` or `function M:foo()`
    if node.kind() == "function_declaration" {
        if let Some(name) = extract_lua_function_name(&node, source) {
            let start_byte = find_doc_comment_start(node, source);
            let content = source
                .get(start_byte..node.end_byte())
                .unwrap_or_default()
                .to_string();

            chunks.push(CodeChunk {
                file_path: String::new(),
                chunk_type: ChunkType::Function,
                chunk_name: name,
                language: "lua".to_string(),
                start_line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                content: content.clone(),
                content_checksum: compute_checksum(&content),
            });
        }
        // Don't recurse into function body - nested items are implementation details
        return;
    }
    // local_function_declaration: `local function foo()`
    else if node.kind() == "local_function_declaration" {
        if let Some(name_node) = node.child_by_field_name("name") {
            let name = source[name_node.byte_range()].to_string();
            let start_byte = find_doc_comment_start(node, source);
            let content = source
                .get(start_byte..node.end_byte())
                .unwrap_or_default()
                .to_string();

            chunks.push(CodeChunk {
                file_path: String::new(),
                chunk_type: ChunkType::Function,
                chunk_name: name,
                language: "lua".to_string(),
                start_line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                content: content.clone(),
                content_checksum: compute_checksum(&content),
            });
        }
        // Don't recurse into function body
        return;
    }
    // variable_declaration with function_definition: `local f = function()`
    else if node.kind() == "variable_declaration" {
        extract_lua_variable_function(node, source, chunks);
        // Don't recurse into variable declaration body
        return;
    }

    // Recursively process children
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        extract_lua_items(child, source, chunks);
    }
}

/// Extract function name from Lua function_declaration node
/// Handles: `function foo()`, `function M.foo()`, `function M:foo()`
fn extract_lua_function_name(node: &Node, source: &str) -> Option<String> {
    // Try named field "name" first
    if let Some(name_node) = node.child_by_field_name("name") {
        return Some(source[name_node.byte_range()].to_string());
    }
    // Fallback: walk children looking for identifier or dot/method index
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "identifier" | "dot_index_expression" | "method_index_expression" => {
                return Some(source[child.byte_range()].to_string());
            }
            _ => {}
        }
    }
    None
}

/// Find the first identifier descendant in a Lua variable_list or assignment node
fn find_lua_var_name(node: Node, source: &str) -> Option<String> {
    if node.kind() == "identifier" {
        return Some(source[node.byte_range()].to_string());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(name) = find_lua_var_name(child, source) {
            return Some(name);
        }
    }
    None
}

/// Check if a node or any descendant contains a function_definition
fn has_function_definition(node: Node) -> bool {
    if node.kind() == "function_definition" {
        return true;
    }
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(has_function_definition);
    found
}

/// Extract function from variable assignment: `local f = function() ... end`
fn extract_lua_variable_function(node: Node, source: &str, chunks: &mut Vec<CodeChunk>) {
    let mut cursor = node.walk();
    let mut var_name = None;
    for child in node.children(&mut cursor) {
        if child.kind() == "assignment_statement" || child.kind() == "variable_list" {
            var_name = var_name.or_else(|| find_lua_var_name(child, source));
        }
        if !has_function_definition(child) {
            continue;
        }
        if let Some(name) = &var_name {
            let content = source[node.byte_range()].to_string();
            push_chunk(
                chunks,
                ChunkType::Function,
                name.clone(),
                "lua",
                node,
                content,
            );
            return; // Only extract one function per variable_declaration
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod chunker_go_lua_tests {
    use super::*;

    #[cfg(feature = "go-ast")]
    #[test]
    fn test_chunk_go_file_functions_methods_and_types() {
        let go_src = r#"package demo

// Add sums two integers.
func Add(a int, b int) int {
    return a + b
}

// Counter holds a running total.
type Counter struct {
    n int
}

func (c *Counter) Inc() {
    c.n++
}

type Incrementer interface {
    Inc()
}
"#;
        let chunks = chunk_go_file(go_src).expect("valid Go source should parse");
        let names: Vec<(&str, ChunkType)> = chunks
            .iter()
            .map(|c| (c.chunk_name.as_str(), c.chunk_type.clone()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("Add", ChunkType::Function),
                ("Counter", ChunkType::Class),
                ("Inc", ChunkType::Function),
                ("Incrementer", ChunkType::Class),
            ]
        );
        assert!(chunks.iter().all(|c| c.language == "go"));
        assert!(chunks.iter().all(|c| !c.content_checksum.is_empty()));
        assert!(chunks[0].content.contains("Add sums two integers"));
        assert!(chunks[1].content.contains("Counter holds a running total"));
    }

    #[cfg(feature = "go-ast")]
    #[test]
    fn test_chunk_go_file_empty_returns_empty() {
        let chunks = chunk_go_file("package empty\n").expect("empty package parses");
        assert!(chunks.is_empty());
    }

    #[cfg(feature = "lua-ast")]
    #[test]
    fn test_chunk_lua_file_all_declaration_forms() {
        let lua_src = r#"-- Top-level greeting
function greet(name)
    return "hi " .. name
end

function M.init(cfg)
    return cfg
end

function M:run(x)
    return x + 1
end

-- Local helper
local function helper(a)
    return a * 2
end

local callback = function(v)
    return v
end

local plain_value = 42
"#;
        let chunks = chunk_lua_file(lua_src).expect("valid Lua source should parse");
        let names: Vec<&str> = chunks.iter().map(|c| c.chunk_name.as_str()).collect();
        assert_eq!(names, vec!["greet", "M.init", "M:run", "helper", "callback"]);
        assert!(chunks.iter().all(|c| c.language == "lua"));
        assert!(chunks.iter().all(|c| c.chunk_type == ChunkType::Function));
        assert!(chunks.iter().all(|c| c.start_line >= 1 && c.end_line >= c.start_line));
        assert!(chunks.iter().all(|c| !c.content_checksum.is_empty()));
    }

    #[cfg(feature = "lua-ast")]
    #[test]
    fn test_chunk_lua_file_empty_returns_empty() {
        let chunks = chunk_lua_file("-- just a comment\nlocal x = 1\n").expect("lua parses");
        assert!(chunks.is_empty());
    }
}
