// Lean 4 standalone file chunker (#2109)
// Extracts theorem, lemma, def, axiom, inductive, structure, abbrev declarations.

const LEAN_DECL_MODIFIERS: &[&str] = &[
    "private ",
    "protected ",
    "noncomputable ",
    "partial ",
    "unsafe ",
    "local ",
    "scoped ",
];

const LEAN_DECL_KEYWORDS: &[&str] = &[
    "theorem ",
    "lemma ",
    "def ",
    "axiom ",
    "inductive ",
    "structure ",
    "abbrev ",
];

fn strip_lean_modifiers(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if let Some(after_at) = s.strip_prefix("@[") {
            if let Some(close) = after_at.find(']') {
                s = &after_at[close + 1..];
                continue;
            }
        }
        let Some(next) = LEAN_DECL_MODIFIERS
            .iter()
            .find_map(|m| s.strip_prefix(m))
        else {
            return s;
        };
        s = next;
    }
}

fn extract_lean_decl_name(trimmed: &str) -> Option<String> {
    if trimmed.is_empty() || trimmed.starts_with("--") || trimmed.starts_with("/-") {
        return None;
    }
    let body = strip_lean_modifiers(trimmed);
    let rest = LEAN_DECL_KEYWORDS
        .iter()
        .find_map(|kw| body.strip_prefix(kw))?
        .trim_start();
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.' || *c == '\'')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn find_lean_decl_end(lines: &[&str], start: usize) -> usize {
    let mut end = start;
    for (idx, line) in lines.iter().enumerate().skip(start + 1) {
        let trimmed = line.trim();
        let is_top_level = !line.starts_with(' ') && !line.starts_with('\t');
        if is_top_level
            && (extract_lean_decl_name(trimmed).is_some()
                || trimmed.starts_with("namespace ")
                || trimmed.starts_with("end ")
                || trimmed.starts_with("section ")
                || trimmed.starts_with("import ")
                || trimmed.starts_with("open "))
        {
            break;
        }
        if !trimmed.is_empty() {
            end = idx;
        }
    }
    end
}

fn chunk_lean_file(source: &str) -> Result<Vec<CodeChunk>, String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut chunks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(name) = extract_lean_decl_name(trimmed) {
            let end_line = find_lean_decl_end(&lines, i);
            let content = lines[i..=end_line].join("\n");
            let checksum = format!("{:x}", md5_hash(content.as_bytes()));
            chunks.push(CodeChunk {
                file_path: String::new(),
                chunk_type: ChunkType::Function,
                chunk_name: name,
                language: "lean".to_string(),
                start_line: i + 1,
                end_line: end_line + 1,
                content,
                content_checksum: checksum,
            });
            i = end_line + 1;
        } else {
            i += 1;
        }
    }
    Ok(chunks)
}

#[cfg(test)]
mod lean_chunker_tests {
    use super::*;

    #[test]
    fn test_chunk_lean_file_extracts_theorems_and_defs() {
        let src = "\
import Mathlib

-- leading comment
@[simp] private theorem add_zero_eq (n : Nat) : n + 0 = n := by
  rfl

noncomputable def helper (x : Nat) : Nat :=
  x + 1

lemma unfinished : True := by
  sorry
";
        let chunks = chunk_lean_file(src).expect("chunk_lean_file should succeed");
        let names: Vec<&str> = chunks.iter().map(|c| c.chunk_name.as_str()).collect();
        assert_eq!(names, vec!["add_zero_eq", "helper", "unfinished"]);
        assert!(chunks.iter().all(|c| c.language == "lean"));
    }
}
