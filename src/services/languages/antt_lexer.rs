#![cfg_attr(coverage_nightly, coverage(off))]
//! Zero-dependency shared byte-range mask lexer for AnTT (`.antt`).
//!
//! Mirrors the exact lexical rules documented in `antt/crates/antt-elab/src/token.rs`:
//! - `--` line comments when preceded by BOL, whitespace, or delimiter `( ) { } ⦃ ⦄ . ; , @ " »` (not `«`).
//! - Byte-by-byte nestable `{- ... -}` block comments (no string parsing inside).
//! - Opaque guillemet names `«...»` (`MaskKind::Name`).
//! - Quoted strings `"..."` with `\` escapes (`MaskKind::String`).
//! - Nestable `{! ... !}` holes (`MaskKind::Hole`), excluding `use M.{!}` immediately after `.`.
//! - Token-leading `?` / `?name` / `?_` holes (`MaskKind::Hole`), never trailing `?` in `get_elem?` or `◌≤?◌`.
//! - Trojan Source bidirectional control characters (`U+202A..=U+202E`, `U+2066..=U+2069`) as `MaskKind::Bidi`.

/// Classification of a contiguous UTF-8 byte range in Rattle or AnTT source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskKind {
    Code,
    Comment,
    String,
    Name,
    Hole,
    ContractAntt,
    Bidi,
}

/// Contiguous half-open UTF-8 byte range `[start, end)` with a `MaskKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskSpan {
    pub start: usize,
    pub end: usize,
    pub kind: MaskKind,
}

/// Returns true if `c` is a Unicode bidirectional override/isolate control char (CVE-2021-42574).
#[inline]
pub fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[inline]
fn is_antt_delimiter(c: char) -> bool {
    matches!(
        c,
        '(' | ')' | '{' | '}' | '⦃' | '⦄' | '.' | ';' | ',' | '@' | '"' | '«' | '»'
    )
}

/// Exact mirror of `antt_elab::token::dashes_begin_a_comment`.
#[inline]
fn dashes_begin_a_comment(src: &str, at: usize) -> bool {
    src[..at]
        .chars()
        .next_back()
        .is_none_or(|c| matches!(c, ' ' | '\n' | '\r' | '\t') || (is_antt_delimiter(c) && c != '«'))
}

#[inline]
fn prev_allows_hole_question(src: &str, at: usize) -> bool {
    src[..at].chars().next_back().is_none_or(|c| {
        c.is_whitespace() || matches!(c, '(' | '{' | '[' | ',' | ';' | ':' | '=' | '|' | '⦃')
    })
}

#[inline]
fn is_antt_name_char(c: char) -> bool {
    !c.is_whitespace() && !is_antt_delimiter(c)
}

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

fn scan_block_comment(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 2;
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        if bytes[i..].starts_with(b"{-") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"-}") {
            depth -= 1;
            i += 2;
        } else {
            let ch = src[i..].chars().next().map_or(1, char::len_utf8);
            i += ch;
        }
    }
    i
}

fn scan_hole_shed(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 2;
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        if bytes[i..].starts_with(b"{!") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"!}") {
            depth -= 1;
            i += 2;
        } else {
            let ch = src[i..].chars().next().map_or(1, char::len_utf8);
            i += ch;
        }
    }
    i
}

fn scan_quoted_string(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next_len = src[i + 1..].chars().next().map_or(1, char::len_utf8);
            i += 1 + next_len;
        } else if bytes[i] == b'"' {
            return i + 1;
        } else if bytes[i] == b'\n' {
            return i;
        } else {
            let ch = src[i..].chars().next().map_or(1, char::len_utf8);
            i += ch;
        }
    }
    i
}

fn scan_guillemet_name(src: &str, start: usize) -> usize {
    let mut i = start + '«'.len_utf8();
    while i < src.len() {
        let Some(ch) = src[i..].chars().next() else {
            break;
        };
        i += ch.len_utf8();
        if ch == '»' {
            break;
        }
    }
    i
}

fn scan_line_comment(src: &str, start: usize) -> usize {
    src[start..].find('\n').map_or(src.len(), |off| start + off)
}

fn scan_question_hole(src: &str, start: usize) -> usize {
    let mut i = start + 1;
    while i < src.len() {
        let Some(ch) = src[i..].chars().next() else {
            break;
        };
        if !is_antt_name_char(ch) {
            break;
        }
        i += ch.len_utf8();
    }
    i
}

/// Lex AnTT source into a total, non-overlapping sequence of `MaskSpan`s.
#[provable_contracts_macros::contract("rattle-antt-v1.yaml", equation = "lex_antt_mask")]
pub fn lex_antt_mask(src: &str) -> Vec<MaskSpan> {
    let mut spans = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let rest = &src[i..];
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if is_bidi_control(ch) {
            let end = i + ch.len_utf8();
            push_span(&mut spans, i, end, MaskKind::Bidi);
            i = end;
        } else if rest.starts_with("{-") {
            let end = scan_block_comment(src, i);
            push_span(&mut spans, i, end, MaskKind::Comment);
            i = end;
        } else if rest.starts_with("--") && dashes_begin_a_comment(src, i) {
            let end = scan_line_comment(src, i);
            push_span(&mut spans, i, end, MaskKind::Comment);
            i = end;
        } else if rest.starts_with("{!") && !src[..i].ends_with('.') {
            let end = scan_hole_shed(src, i);
            push_span(&mut spans, i, end, MaskKind::Hole);
            i = end;
        } else if ch == '«' {
            let end = scan_guillemet_name(src, i);
            push_span(&mut spans, i, end, MaskKind::Name);
            i = end;
        } else if ch == '"' {
            let end = scan_quoted_string(src, i);
            push_span(&mut spans, i, end, MaskKind::String);
            i = end;
        } else if ch == '?' && prev_allows_hole_question(src, i) {
            let end = scan_question_hole(src, i);
            push_span(&mut spans, i, end, MaskKind::Hole);
            i = end;
        } else {
            let end = i + ch.len_utf8();
            push_span(&mut spans, i, end, MaskKind::Code);
            i = end;
        }
    }
    spans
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
    fn test_antt_nested_comments_and_strings() {
        let src = "x : ℕ {- outer {- ?hole -} still comment -} -- ?line\ny = \"?not_a_hole\"\n";
        let spans = lex_antt_mask(src);
        assert_total_partition(src, &spans);
        assert!(spans.iter().all(|s| s.kind != MaskKind::Hole));
    }

    #[test]
    fn test_antt_hole_vs_identifier_question_mark() {
        let src = "f : get_elem? → ◌≤?◌ → is_empty? → _ → ?goal → (?x) → ?_ → {! shed !}\n";
        let spans = lex_antt_mask(src);
        assert_total_partition(src, &spans);
        let holes: Vec<&str> = spans
            .iter()
            .filter(|s| s.kind == MaskKind::Hole)
            .map(|s| &src[s.start..s.end])
            .collect();
        assert_eq!(holes, vec!["?goal", "?x", "?_", "{! shed !}"]);
    }

    #[test]
    fn test_antt_guillemet_and_dot_bang_import() {
        let src = "use M.{!}\n«axiom» : «a -- b ?x»\n";
        let spans = lex_antt_mask(src);
        assert_total_partition(src, &spans);
        assert!(spans.iter().all(|s| s.kind != MaskKind::Hole));
        assert!(spans.iter().all(|s| s.kind != MaskKind::Comment));
        let names: Vec<&str> = spans
            .iter()
            .filter(|s| s.kind == MaskKind::Name)
            .map(|s| &src[s.start..s.end])
            .collect();
        assert_eq!(names, vec!["«axiom»", "«a -- b ?x»"]);
    }

    #[test]
    fn test_antt_bidi_detection() {
        let src = "x : \u{202E}ℕ\n";
        let spans = lex_antt_mask(src);
        assert_total_partition(src, &spans);
        assert!(spans.iter().any(|s| s.kind == MaskKind::Bidi));
    }
}
