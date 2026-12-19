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

fn matches_closing_hashes(bytes: &[u8], quote_pos: usize, hashes: usize) -> bool {
    (0..hashes).all(|h| bytes.get(quote_pos + 1 + h) == Some(&b'#'))
}

fn scan_raw_string_body(src: &str, mut i: usize, hashes: usize) -> usize {
    let bytes = src.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'"' && matches_closing_hashes(bytes, i, hashes) {
            return i + 1 + hashes;
        }
        i += src[i..].chars().next().map_or(1, char::len_utf8);
    }
    bytes.len()
}

/// Try to scan a Rust raw string (`r"..."`, `r#"..."#`, `br#"..."#`) starting at `start`.
fn try_scan_raw_string(src: &str, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut i = start + usize::from(bytes.get(start) == Some(&b'b'));
    if bytes.get(i) != Some(&b'r') {
        return None;
    }
    i += 1;
    let hashes = bytes[i..].iter().take_while(|&&b| b == b'#').count();
    i += hashes;
    (bytes.get(i) == Some(&b'"')).then(|| scan_raw_string_body(src, i + 1, hashes))
}

fn scan_escaped_char_end(src: &str, mut i: usize) -> Option<usize> {
    while let Some(ch) = src[i..].chars().next() {
        i += ch.len_utf8();
        if ch == '\'' {
            return Some(i);
        }
        if ch == '\n' {
            return None;
        }
    }
    None
}

/// Try to scan a Rust char literal (`'a'`, `'\''`, `'\n'`, `'\u{1234}'`) without swallowing lifetimes (`'a`).
fn try_scan_char_literal(src: &str, start: usize) -> Option<usize> {
    let mut chars = src[start + 1..].chars();
    let first = chars.next()?;
    if first == '\\' {
        return scan_escaped_char_end(src, start + 2);
    }
    if first == '\'' || first == '\n' {
        return None;
    }
    (chars.next() == Some('\'')).then_some(start + 1 + first.len_utf8() + 1)
}

fn scan_brace_depth_in_slice(slice: &str, depth: &mut usize) -> Option<usize> {
    for (off, ch) in slice.char_indices() {
        if ch == '{' {
            *depth += 1;
        } else if ch == '}' {
            *depth -= 1;
            if *depth == 0 {
                return Some(off + 1);
            }
        }
    }
    None
}

/// Find the closing `}` of an AnTT contract brace starting at `open_brace`,
/// respecting AnTT `--` comments, nested `{- ... -}` comments, strings, guillemets, and nested `{}`.
fn find_antt_contract_brace_end(src: &str, open_brace: usize) -> usize {
    let inner = &src[open_brace + 1..];
    let mut depth = 1usize;
    for span in lex_antt_mask(inner) {
        if span.kind != MaskKind::Code {
            continue;
        }
        if let Some(rel_end) = scan_brace_depth_in_slice(&inner[span.start..span.end], &mut depth) {
            return open_brace + 1 + span.start + rel_end;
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

/// Try to scan a comment, string, raw string, or char literal at `i`.
fn try_scan_rattle_trivia(src: &str, i: usize, ch: char) -> Option<(usize, MaskKind)> {
    let rest = &src[i..];
    if rest.starts_with("//") {
        let end = rest.find('\n').map_or(src.len(), |off| i + off);
        return Some((end, MaskKind::Comment));
    }
    if rest.starts_with("/*") {
        return Some((scan_rust_block_comment(src, i), MaskKind::Comment));
    }
    if let Some(end) = try_scan_raw_string(src, i) {
        return Some((end, MaskKind::String));
    }
    if rest.starts_with("b\"") {
        return Some((scan_rust_string(src, i + 1), MaskKind::String));
    }
    if ch == '"' {
        return Some((scan_rust_string(src, i), MaskKind::String));
    }
    if ch == '\'' {
        return try_scan_char_literal(src, i).map(|end| (end, MaskKind::String));
    }
    None
}

fn push_contract_antt_spans(src: &str, start: usize, end: usize, spans: &mut Vec<MaskSpan>) {
    for sub in lex_antt_mask(&src[start..end]) {
        let kind = if sub.kind == MaskKind::Code {
            MaskKind::ContractAntt
        } else {
            sub.kind
        };
        push_span(spans, start + sub.start, start + sub.end, kind);
    }
}

fn step_rattle_code_token(
    src: &str,
    i: usize,
    ch: char,
    contract_armed: &mut bool,
    spans: &mut Vec<MaskSpan>,
) -> usize {
    if ch == '{' && *contract_armed {
        *contract_armed = false;
        let end = find_antt_contract_brace_end(src, i);
        push_contract_antt_spans(src, i, end, spans);
        return end;
    }
    if ch.is_alphabetic() || ch == '_' {
        let end = scan_ident_and_update_contract(src, i, contract_armed);
        push_span(spans, i, end, MaskKind::Code);
        return end;
    }
    if matches!(ch, ';' | '{' | '}') {
        *contract_armed = false;
    }
    let end = i + ch.len_utf8();
    push_span(spans, i, end, MaskKind::Code);
    end
}

/// Lex Rattle (`.rt`) source into a total, non-overlapping sequence of `MaskSpan`s.
#[provable_contracts_macros::contract("rattle-antt-v1.yaml", equation = "lex_rattle_mask")]
pub fn lex_rattle_mask(src: &str) -> Vec<MaskSpan> {
    let mut spans = Vec::new();
    let mut i = 0usize;
    let mut contract_armed = false;

    while let Some(ch) = src[i..].chars().next() {
        if is_bidi_control(ch) {
            let end = i + ch.len_utf8();
            push_span(&mut spans, i, end, MaskKind::Bidi);
            i = end;
        } else if let Some((end, kind)) = try_scan_rattle_trivia(src, i, ch) {
            push_span(&mut spans, i, end, kind);
            i = end;
        } else {
            i = step_rattle_code_token(src, i, ch, &mut contract_armed, &mut spans);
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

fn has_rattle_bazel_marker(project_path: &Path) -> bool {
    ["BUILD.bazel", "BUILD", "MODULE.bazel"].iter().any(|name| {
        std::fs::read_to_string(project_path.join(name))
            .map(|c| {
                c.contains("rattle_library")
                    || c.contains("rattle_binary")
                    || c.contains("rattle_logic")
                    || c.contains("@rattle")
            })
            .unwrap_or(false)
    })
}

/// Content-sniff gate determining whether `project_path` is a Rattle/AnTT repository.
#[provable_contracts_macros::contract("rattle-antt-v1.yaml", equation = "is_rattle_project")]
pub fn is_rattle_project(project_path: &Path) -> bool {
    if project_path.join("antt-project.json").is_file() || has_rattle_bazel_marker(project_path) {
        return true;
    }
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
