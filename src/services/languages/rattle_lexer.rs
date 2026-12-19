#![cfg_attr(coverage_nightly, coverage(off))]
//! Zero-dependency shared byte-range mask lexer and content-sniff gate for Rattle (`.rt`).
//!
//! Handles Rust-like surface syntax (`//`, nested `/* ... */`, raw strings `r#"..."#`,
//! byte/raw-byte strings, char literals vs lifetimes `'a`, bidi detection) and
//! mode-switches into `antt_lexer::lex_antt_mask` inside Rattle contract braces
//! (`requires`, `ensures`, `requires*`, `ensures*`, `requires io`, `always io`,
//! `ensures io`, `total_if`, `panics_only_if`, `canceled`, `spec`, `ghost`).

use std::path::Path;

pub use super::antt_lexer::{is_bidi_control, lex_antt_mask, MaskKind, MaskSpan};

const RATTLE_CONTRACT_KEYWORDS: &[&str] = &[
    "requires",
    "ensures",
    "total_if",
    "panics_only_if",
    "canceled",
    "spec",
    "ghost",
    "always",
];

fn push_span(spans: &mut Vec<MaskSpan>, start: usize, end: usize, kind: MaskKind) {
    if start >= end {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.kind == kind && last.end == start {
            last.end = end;
            return;
        }
    }
    spans.push(MaskSpan { start, end, kind });
}

fn scan_rust_block_comment(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 2;
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        if bytes[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
        } else {
            let ch = src[i..].chars().next().map_or(1, char::len_utf8);
            i += ch;
        }
    }
    i
}

fn scan_rust_string(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next_len = src[i + 1..].chars().next().map_or(1, char::len_utf8);
            i += 1 + next_len;
        } else if bytes[i] == b'"' {
            return i + 1;
        } else {
            let ch = src[i..].chars().next().map_or(1, char::len_utf8);
            i += ch;
        }
    }
    i
}

/// Try to scan a Rust raw string (`r"..."`, `r#"..."#`, `br#"..."#`) starting at `start`.
fn try_scan_raw_string(src: &str, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut i = start;
    if bytes.get(i) == Some(&b'b') {
        i += 1;
    }
    if bytes.get(i) != Some(&b'r') {
        return None;
    }
    i += 1;
    let mut hashes = 0usize;
    while bytes.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let mut h = 0;
            while h < hashes && bytes.get(i + 1 + h) == Some(&b'#') {
                h += 1;
            }
            if h == hashes {
                return Some(i + 1 + hashes);
            }
        }
        let ch = src[i..].chars().next().map_or(1, char::len_utf8);
        i += ch;
    }
    Some(bytes.len())
}

/// Try to scan a Rust char literal (`'a'`, `'\''`, `'\n'`, `'\u{1234}'`) without swallowing lifetimes (`'a`).
fn try_scan_char_literal(src: &str, start: usize) -> Option<usize> {
    let rest = &src[start + 1..];
    let mut chars = rest.chars();
    let first = chars.next()?;
    if first == '\\' {
        let mut i = start + 2;
        while i < src.len() {
            let ch = src[i..].chars().next()?;
            i += ch.len_utf8();
            if ch == '\'' {
                return Some(i);
            }
            if ch == '\n' {
                return None;
            }
        }
        None
    } else if first != '\'' && first != '\n' {
        let second = chars.next()?;
        if second == '\'' {
            Some(start + 1 + first.len_utf8() + 1)
        } else {
            None
        }
    } else {
        None
    }
}

/// Find the closing `}` of an AnTT contract brace starting at `open_brace`,
/// respecting AnTT `--` comments, nested `{- ... -}` comments, strings, guillemets, and nested `{}`.
fn find_antt_contract_brace_end(src: &str, open_brace: usize) -> usize {
    let inner = &src[open_brace + 1..];
    let sub_spans = lex_antt_mask(inner);
    let mut depth = 1usize;
    for span in sub_spans {
        if span.kind != MaskKind::Code {
            continue;
        }
        for (off, ch) in inner[span.start..span.end].char_indices() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    return open_brace + 1 + span.start + off + 1;
                }
            }
        }
    }
    src.len()
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Scan an identifier starting at `start` and update whether a contract header is armed.
fn scan_ident_and_update_contract(src: &str, start: usize, contract_armed: &mut bool) -> usize {
    let mut i = start;
    while i < src.len() {
        let Some(ch) = src[i..].chars().next() else {
            break;
        };
        if !is_ident_char(ch) {
            break;
        }
        i += ch.len_utf8();
    }
    let word = &src[start..i];
    if RATTLE_CONTRACT_KEYWORDS.contains(&word) {
        *contract_armed = true;
    } else if matches!(word, "where" | "fn" | "struct" | "enum" | "trait" | "impl") {
        *contract_armed = false;
    }
    i
}

/// Lex Rattle (`.rt`) source into a total, non-overlapping sequence of `MaskSpan`s.
#[provable_contracts_macros::contract("rattle-antt-v1.yaml", equation = "lex_rattle_mask")]
pub fn lex_rattle_mask(src: &str) -> Vec<MaskSpan> {
    let mut spans = Vec::new();
    let mut i = 0usize;
    let mut contract_armed = false;

    while i < src.len() {
        let rest = &src[i..];
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if is_bidi_control(ch) {
            let end = i + ch.len_utf8();
            push_span(&mut spans, i, end, MaskKind::Bidi);
            i = end;
        } else if rest.starts_with("//") {
            let end = rest.find('\n').map_or(src.len(), |off| i + off);
            push_span(&mut spans, i, end, MaskKind::Comment);
            i = end;
        } else if rest.starts_with("/*") {
            let end = scan_rust_block_comment(src, i);
            push_span(&mut spans, i, end, MaskKind::Comment);
            i = end;
        } else if let Some(end) = try_scan_raw_string(src, i) {
            push_span(&mut spans, i, end, MaskKind::String);
            i = end;
        } else if rest.starts_with("b\"") {
            let end = scan_rust_string(src, i + 1);
            push_span(&mut spans, i, end, MaskKind::String);
            i = end;
        } else if ch == '"' {
            let end = scan_rust_string(src, i);
            push_span(&mut spans, i, end, MaskKind::String);
            i = end;
        } else if ch == '\'' {
            if let Some(end) = try_scan_char_literal(src, i) {
                push_span(&mut spans, i, end, MaskKind::String);
                i = end;
            } else {
                push_span(&mut spans, i, i + 1, MaskKind::Code);
                i += 1;
            }
        } else if ch == '{' && contract_armed {
            contract_armed = false;
            let end = find_antt_contract_brace_end(src, i);
            for sub in lex_antt_mask(&src[i..end]) {
                let kind = if sub.kind == MaskKind::Code {
                    MaskKind::ContractAntt
                } else {
                    sub.kind
                };
                push_span(&mut spans, i + sub.start, i + sub.end, kind);
            }
            i = end;
        } else if ch.is_alphabetic() || ch == '_' {
            let end = scan_ident_and_update_contract(src, i, &mut contract_armed);
            push_span(&mut spans, i, end, MaskKind::Code);
            i = end;
        } else {
            if matches!(ch, ';' | '{' | '}') {
                contract_armed = false;
            }
            let end = i + ch.len_utf8();
            push_span(&mut spans, i, end, MaskKind::Code);
            i = end;
        }
    }
    spans
}

/// Content-sniff heuristic on the first 8 KB of a `.rt` file to avoid `.rt` collisions
/// (e.g. react-templates, Request Tracker).
pub fn looks_like_rattle_source(src: &str) -> bool {
    let mut cap = src.len().min(8192);
    while cap > 0 && !src.is_char_boundary(cap) {
        cap -= 1;
    }
    let head = &src[..cap];
    const MARKERS: &[&str] = &[
        "requires ",
        "requires{",
        "requires*",
        "ensures ",
        "ensures{",
        "ensures*",
        "ghost ",
        "ghost{",
        "total_if",
        "panics_only_if",
        "#![total",
        "#[total",
        "#![never_panics",
        "#[never_panics",
        "#![dialect(Rust)]",
        "prove!",
    ];
    MARKERS.iter().any(|m| head.contains(m))
}

/// Content-sniff gate determining whether `project_path` is a Rattle/AnTT repository.
#[provable_contracts_macros::contract("rattle-antt-v1.yaml", equation = "is_rattle_project")]
pub fn is_rattle_project(project_path: &Path) -> bool {
    if project_path.join("antt-project.json").is_file() {
        return true;
    }
    for build_name in ["BUILD.bazel", "BUILD", "MODULE.bazel"] {
        let p = project_path.join(build_name);
        if let Ok(content) = std::fs::read_to_string(&p) {
            if content.contains("rattle_library")
                || content.contains("rattle_binary")
                || content.contains("rattle_logic")
                || content.contains("@rattle")
            {
                return true;
            }
        }
    }
    // Check shallow .rt files (up to depth 3) for Rattle syntax markers
    walkdir::WalkDir::new(project_path)
        .max_depth(3)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("rt"))
        .take(16)
        .any(|e| {
            std::fs::read_to_string(e.path())
                .map(|s| looks_like_rattle_source(&s))
                .unwrap_or(false)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_total_partition(src: &str, spans: &[MaskSpan]) {
        if src.is_empty() {
            assert!(spans.is_empty());
            return;
        }
        assert_eq!(spans[0].start, 0);
        assert_eq!(spans[spans.len() - 1].end, src.len());
        for w in spans.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
        for s in spans {
            assert!(src.is_char_boundary(s.start));
            assert!(src.is_char_boundary(s.end));
            assert!(s.start < s.end);
        }
    }

    #[test]
    fn test_rattle_contract_brace_mode_switch_with_primes_and_comments() {
        let src = r#"pub fn inc<'a>(x: &'a u64) -> u64
    requires { x' : ℕ -- comment with } brace
        {- nested {- } -} comment -}
        ∧ x' ≡ x
    }
    ensures { result ≡ x + 1 }
{
    *x + 1
}
"#;
        let spans = lex_rattle_mask(src);
        assert_total_partition(src, &spans);
        assert!(spans.iter().any(|s| s.kind == MaskKind::ContractAntt));
        // Ensure body `{ *x + 1 }` is lexed as Code (not swallowed by `x'` prime!)
        let code_text: String = spans
            .iter()
            .filter(|s| s.kind == MaskKind::Code)
            .map(|s| &src[s.start..s.end])
            .collect();
        assert!(code_text.contains("*x + 1"));
    }

    #[test]
    fn test_rattle_nested_comments_raw_strings_and_bidi() {
        let src = "/* outer /* inner */ still */ let s = r##\"requires { }\"##; // \u{202E}\n";
        let spans = lex_rattle_mask(src);
        assert_total_partition(src, &spans);
        assert!(spans.iter().all(|s| s.kind != MaskKind::ContractAntt));
    }

    #[test]
    fn test_rt_content_sniff_rejects_react_template() {
        let react_rt = "<div className=\"app\"><span>{this.props.name}</span></div>\n";
        assert!(!looks_like_rattle_source(react_rt));
        let rattle_rt = "pub fn add(a: u64, b: u64) -> u64 requires { a + b < 100 } { a + b }\n";
        assert!(looks_like_rattle_source(rattle_rt));
    }
}
