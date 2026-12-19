// AnTT (.antt) standalone mask-driven layout-aware file chunker (#2561)
// Consumes `antt_lexer::lex_antt_mask` so `--` comments, nested `{- -}` comments,
// quoted strings, and `«...»` guillemet names never corrupt declaration boundaries.

fn mask_antt_code_view(source: &str) -> String {
    use crate::services::languages::antt_lexer::{lex_antt_mask, MaskKind};
    let mut out = String::with_capacity(source.len());
    for span in lex_antt_mask(source) {
        let slice = &source[span.start..span.end];
        if matches!(span.kind, MaskKind::Code | MaskKind::Hole | MaskKind::Name) {
            out.push_str(slice);
        } else {
            for ch in slice.chars() {
                out.push(if ch == '\n' { '\n' } else { ' ' });
            }
        }
    }
    out
}

const ANTT_DECL_MODIFIERS: &[&str] = &["pub ", "abbrev ", "unfoldable ", "instance "];

fn strip_antt_modifiers(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        let Some(next) = ANTT_DECL_MODIFIERS
            .iter()
            .find_map(|m| s.strip_prefix(m))
        else {
            return s;
        };
        s = next;
    }
}

fn is_antt_decl_name_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '(' | ')' | '{' | '}' | '⦃' | '⦄' | ';' | ',' | ':')
}

fn extract_antt_ident(s: &str) -> String {
    s.trim_start()
        .chars()
        .take_while(|&c| is_antt_decl_name_char(c))
        .collect()
}

fn parse_antt_decl_header(trimmed: &str) -> Option<(ChunkType, String)> {
    if trimmed.is_empty()
        || trimmed.starts_with("from ")
        || trimmed.starts_with("use ")
        || trimmed.starts_with("open ")
        || trimmed.starts_with("infix")
        || trimmed.starts_with("unfolding ")
    {
        return None;
    }
    let body = strip_antt_modifiers(trimmed);
    if let Some(rest) = body.strip_prefix("data ") {
        let name = extract_antt_ident(rest);
        return (!name.is_empty()).then_some((ChunkType::Enum, name));
    }
    if let Some(rest) = body.strip_prefix("record ") {
        let name = extract_antt_ident(rest);
        return (!name.is_empty()).then_some((ChunkType::Struct, name));
    }
    if let Some(rest) = body.strip_prefix("mod ") {
        let name = extract_antt_ident(rest);
        return (!name.is_empty()).then_some((ChunkType::Module, name));
    }
    if let Some(rest) = body.strip_prefix("ruleset ") {
        let name = extract_antt_ident(rest);
        return (!name.is_empty()).then_some((ChunkType::Function, name));
    }
    if let Some(rest) = body.strip_prefix("axiom ") {
        let name = extract_antt_ident(strip_antt_modifiers(rest));
        return (!name.is_empty()).then_some((ChunkType::Function, name));
    }
    if body == "mutual" || body.starts_with("mutual ") {
        return Some((ChunkType::Module, "mutual".to_string()));
    }
    // Signature declaration: `name [{levels}] : Type`
    let name = extract_antt_ident(body);
    if name.is_empty() {
        return None;
    }
    let after_name = body[name.len()..].trim_start();
    if after_name.starts_with(':')
        || (after_name.starts_with('{') && after_name.contains("} :"))
        || (after_name.starts_with('(') && after_name.contains(") :"))
    {
        return Some((ChunkType::Function, name));
    }
    None
}

fn find_antt_decl_end(masked_lines: &[&str], start: usize, base_indent: usize, name: &str) -> usize {
    let mut end = start;
    for (idx, line) in masked_lines.iter().enumerate().skip(start + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent < base_indent {
            break;
        }
        if indent == base_indent {
            // Keep equation clauses belonging to the same `name` attached to this chunk
            let clause_head = extract_antt_ident(trimmed);
            let is_same_clause = clause_head == name && !trimmed[clause_head.len()..].trim_start().starts_with(':');
            if !is_same_clause {
                break;
            }
        }
        end = idx;
    }
    end
}

fn chunk_antt_file(source: &str) -> Result<Vec<CodeChunk>, String> {
    let raw_lines: Vec<&str> = source.lines().collect();
    let masked = mask_antt_code_view(source);
    let masked_lines: Vec<&str> = masked.lines().collect();
    let mut chunks = Vec::new();
    let mut i = 0usize;

    while i < masked_lines.len() {
        let line = masked_lines[i];
        let trimmed = line.trim();
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            if let Some((chunk_type, name)) = parse_antt_decl_header(trimmed) {
                let end = find_antt_decl_end(&masked_lines, i, indent, &name)
                    .min(raw_lines.len().saturating_sub(1));
                let content = raw_lines[i..=end].join("\n");
                let checksum = format!("{:x}", md5_hash(content.as_bytes()));
                chunks.push(CodeChunk {
                    file_path: String::new(),
                    chunk_type,
                    chunk_name: name,
                    language: "antt".to_string(),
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
mod antt_chunker_tests {
    use super::*;

    #[test]
    fn test_chunk_antt_file_extracts_data_axiom_and_clauses() {
        let src = "\
from Core use ℕ

{- nested {- data Fake : Type -} comment -}

data Bool : Type where
  true : Bool
  false : Bool

pub unfoldable not : Bool → Bool
not true = false
not false = true

axiom lem : Type
";
        let chunks = chunk_antt_file(src).expect("chunk_antt_file should succeed");
        let names: Vec<&str> = chunks.iter().map(|c| c.chunk_name.as_str()).collect();
        assert_eq!(names, vec!["Bool", "not", "lem"]);
        assert!(chunks[1].content.contains("not true = false"));
        assert!(chunks[1].content.contains("not false = true"));
        assert!(chunks.iter().all(|c| c.language == "antt"));
    }
}
