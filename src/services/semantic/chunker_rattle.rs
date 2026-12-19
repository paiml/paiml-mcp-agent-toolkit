// Rattle (.rt) standalone mask-driven file chunker (#2561)
// Consumes `rattle_lexer::lex_rattle_mask` so comments, raw strings, and AnTT
// contract braces (`requires { ... }`, `ensures { ... }`, etc.) never corrupt
// item boundaries or detach multi-line contract clauses from their functions.

fn mask_rattle_code_only(source: &str) -> String {
    use crate::services::languages::rattle_lexer::{lex_rattle_mask, MaskKind};
    let mut out = String::with_capacity(source.len());
    for span in lex_rattle_mask(source) {
        let slice = &source[span.start..span.end];
        if span.kind == MaskKind::Code {
            out.push_str(slice);
        } else {
            for ch in slice.chars() {
                out.push(if ch == '\n' { '\n' } else { ' ' });
            }
        }
    }
    out
}

const RATTLE_ITEM_PREFIXES: &[&str] = &[
    "pub(crate) ",
    "pub(super) ",
    "pub ",
    "async ",
    "const ",
    "unsafe ",
    "asm ",
    "ghost ",
];

fn strip_rattle_modifiers(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if let Some(rest) = s.strip_prefix("extern ") {
            let rest = rest.trim_start();
            if let Some(after_q) = rest.strip_prefix('"') {
                if let Some(end_q) = after_q.find('"') {
                    s = &after_q[end_q + 1..];
                    continue;
                }
            }
            s = rest;
            continue;
        }
        let Some(next) = RATTLE_ITEM_PREFIXES
            .iter()
            .find_map(|p| s.strip_prefix(p))
        else {
            return s;
        };
        s = next;
    }
}

const RATTLE_ITEM_KEYWORDS: &[(&str, ChunkType)] = &[
    ("fn ", ChunkType::Function),
    ("struct ", ChunkType::Struct),
    ("enum ", ChunkType::Enum),
    ("trait ", ChunkType::Trait),
    ("type ", ChunkType::TypeAlias),
    ("mod ", ChunkType::Module),
];

fn match_rattle_item_keyword(body: &str) -> Option<(ChunkType, &str)> {
    for &(kw, ref kind) in RATTLE_ITEM_KEYWORDS {
        if let Some(rest) = body.strip_prefix(kw) {
            return Some((kind.clone(), rest));
        }
    }
    let rest = body.strip_prefix("impl")?.trim_start();
    let valid = !rest.is_empty() && (rest.starts_with('<') || body.starts_with("impl "));
    valid.then_some((ChunkType::Impl, rest))
}

fn parse_rattle_item_header(trimmed: &str) -> Option<(ChunkType, String)> {
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let body = strip_rattle_modifiers(trimmed);
    let (kind, rest) = match_rattle_item_keyword(body)?;
    let name: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
        .collect();
    Some((kind, if name.is_empty() { "impl".to_string() } else { name }))
}

fn advance_brace_line(line: &str, brace_depth: &mut i32, saw_open: &mut bool) -> bool {
    for ch in line.chars() {
        if ch == '{' {
            *brace_depth += 1;
            *saw_open = true;
        } else if ch == '}' {
            *brace_depth -= 1;
            if *saw_open && *brace_depth <= 0 {
                return true;
            }
        } else if ch == ';' && !*saw_open {
            return true;
        }
    }
    false
}

fn find_rattle_item_end(masked_lines: &[&str], start: usize) -> usize {
    let mut brace_depth: i32 = 0;
    let mut saw_open = false;
    for (idx, line) in masked_lines.iter().enumerate().skip(start) {
        if advance_brace_line(line, &mut brace_depth, &mut saw_open) {
            return idx;
        }
    }
    masked_lines.len().saturating_sub(1)
}

fn chunk_rattle_file(source: &str) -> Result<Vec<CodeChunk>, String> {
    let raw_lines: Vec<&str> = source.lines().collect();
    let masked = mask_rattle_code_only(source);
    let masked_lines: Vec<&str> = masked.lines().collect();
    let mut chunks = Vec::new();
    let mut i = 0usize;

    while i < masked_lines.len() {
        let trimmed = masked_lines[i].trim();
        let indent = masked_lines[i].len() - masked_lines[i].trim_start().len();
        if indent == 0 {
            if let Some((chunk_type, name)) = parse_rattle_item_header(trimmed) {
                let end = find_rattle_item_end(&masked_lines, i).min(raw_lines.len().saturating_sub(1));
                let content = raw_lines[i..=end].join("\n");
                let checksum = format!("{:x}", md5_hash(content.as_bytes()));
                chunks.push(CodeChunk {
                    file_path: String::new(),
                    chunk_type,
                    chunk_name: name,
                    language: "rattle".to_string(),
                    start_line: i + 1,
                    end_line: end + 1,
                    content,
                    content_checksum: checksum,
                });
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    Ok(chunks)
}

#[cfg(test)]
mod rattle_chunker_tests {
    use super::*;

    #[test]
    fn test_chunk_rattle_keeps_multiline_contracts_with_fn() {
        let src = "\
pub fn add_checked(a: u64, b: u64) -> u64
    requires { a' : ℕ -- comment with } brace
        ∧ a + b < 1000
    }
    ensures { result ≡ a + b }
{
    a + b
}

/* pub fn commented_out() {} */

pub struct Counter {
    pub value: u64,
}
";
        let chunks = chunk_rattle_file(src).expect("chunk_rattle_file should succeed");
        let names: Vec<&str> = chunks.iter().map(|c| c.chunk_name.as_str()).collect();
        assert_eq!(names, vec!["add_checked", "Counter"]);
        assert!(chunks[0].content.contains("requires"));
        assert!(chunks[0].content.contains("ensures"));
        assert!(chunks[0].content.contains("a + b"));
        assert_eq!(chunks[0].chunk_type, ChunkType::Function);
        assert_eq!(chunks[1].chunk_type, ChunkType::Struct);
    }
}
