// The items that one `dead_code` message of rustc names (#2803)
// Included from cargo_dead_code_analyzer.rs - shares parent module scope

/// Every item that a `dead_code` message names.
///
/// rustc puts the unused methods, fields and variants of one type into one
/// message, and from seven on it no longer writes their names into the text.
/// Each item has its own primary span in both cases.
#[provable_contracts_macros::contract("dead-items-v1.yaml", equation = "dead_items_per_message")]
fn dead_items_in(message: &Value) -> Vec<(PathBuf, DeadItem)> {
    let text = message["message"].as_str().unwrap_or_default();
    if !text.contains("never") {
        return Vec::new();
    }
    let spans: Vec<&Value> = message["spans"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|span| span["is_primary"].as_bool() == Some(true))
        .collect();
    let named: Vec<&str> = text.split('`').skip(1).step_by(2).collect();
    let item = |(at, span): (usize, &&Value)| {
        let source = span["text"][0]["text"].as_str().unwrap_or_default();
        let column = span["column_start"].as_u64()? as usize;
        let before: String = source.chars().take(column.saturating_sub(1)).collect();
        let name = if named.len() == spans.len() {
            named[at].to_string()
        } else {
            marked_text(&span["text"][0])
        };
        let found = DeadItem {
            name,
            kind: dead_kind(text, &before),
            line: span["line_start"].as_u64()? as usize,
            column,
            message: text.to_string(),
        };
        Some((PathBuf::from(span["file_name"].as_str()?), found))
    };
    spans.iter().enumerate().filter_map(item).collect()
}

/// The part of a source line that a span marks. Its bounds count characters from 1.
fn marked_text(line: &Value) -> String {
    let bound = |key: &str| {
        line[key]
            .as_u64()
            .map_or(0, |n| n.saturating_sub(1) as usize)
    };
    let (start, end) = (bound("highlight_start"), bound("highlight_end"));
    let text = line["text"].as_str().unwrap_or_default();
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

/// The kind that the noun of the message names: "associated function `x` is never used",
/// "multiple methods are never used". "Associated items" are of mixed kinds, and there the
/// keyword in front of the item tells: `before` is its source line up to the name.
fn dead_kind(message: &str, before: &str) -> DeadCodeKind {
    let subject = message.split('`').next().unwrap_or_default();
    let subject = subject.split(" are never").next().unwrap_or_default();
    match subject.split_whitespace().last().unwrap_or_default() {
        "function" | "functions" => DeadCodeKind::Function,
        "method" | "methods" => DeadCodeKind::Method,
        "struct" | "structs" => DeadCodeKind::Struct,
        "enum" | "enums" => DeadCodeKind::Enum,
        "variant" | "variants" => DeadCodeKind::Variant,
        "field" | "fields" => DeadCodeKind::Field,
        "constant" | "constants" => DeadCodeKind::Constant,
        "static" | "statics" => DeadCodeKind::Static,
        "module" | "modules" => DeadCodeKind::Module,
        "trait" | "traits" => DeadCodeKind::Trait,
        "alias" | "aliases" => DeadCodeKind::TypeAlias,
        "items" if before.trim_end().ends_with("fn") => DeadCodeKind::Method,
        "items" if before.trim_end().ends_with("const") => DeadCodeKind::Constant,
        _ => DeadCodeKind::Other("unknown".to_string()),
    }
}
