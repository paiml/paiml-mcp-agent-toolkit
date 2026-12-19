//! Vendored golden corpus tests for Rattle (`.rt`) & AnTT (`.antt`) (#2562).
//!
//! Uses only `CARGO_MANIFEST_DIR`-relative fixtures under `tests/fixtures/rattle_antt/`
//! (zero hardcoded local paths) and verifies exact chunk names, non-overlapping UTF-8
//! boundaries, and exact `CB-1060`–`CB-1066` finding counts.

use super::*;
use crate::services::languages::antt_lexer::lex_antt_mask;
use crate::services::languages::rattle_lexer::{is_rattle_project, lex_rattle_mask};
use crate::services::semantic::{chunk_code, Language};
use std::path::PathBuf;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rattle_antt")
}

fn assert_valid_partition(src: &str, spans: &[crate::services::languages::antt_lexer::MaskSpan]) {
    assert!(!spans.is_empty());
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
fn test_golden_rattle_fixture_lexer_and_chunker() {
    let path = fixture_dir().join("sample.rt");
    let src = std::fs::read_to_string(&path).expect("sample.rt fixture must exist");
    let spans = lex_rattle_mask(&src);
    assert_valid_partition(&src, &spans);

    let chunks = chunk_code(&src, Language::Rattle).expect("chunk_code(Rattle) must succeed");
    let names: Vec<&str> = chunks.iter().map(|c| c.chunk_name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "add_checked",
            "Counter",
            "verified_abi_fn",
            "raw_asm_stub",
            "with_todo",
            "allowed_panic",
        ]
    );
    assert!(chunks[0].content.contains("requires"));
    assert!(chunks[0].content.contains("ensures"));
    for w in chunks.windows(2) {
        assert!(w[0].end_line < w[1].start_line);
    }
}

#[test]
fn test_golden_antt_fixture_lexer_and_chunker() {
    let path = fixture_dir().join("sample.antt");
    let src = std::fs::read_to_string(&path).expect("sample.antt fixture must exist");
    let spans = lex_antt_mask(&src);
    assert_valid_partition(&src, &spans);

    let chunks = chunk_code(&src, Language::Antt).expect("chunk_code(Antt) must succeed");
    let names: Vec<&str> = chunks.iter().map(|c| c.chunk_name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Bool",
            "Pair",
            "not",
            "get_elem?",
            "«axiom»",
            "allowed_ax",
            "unaudited_ax",
            "open_proof",
            "shed_proof",
        ]
    );
    for w in chunks.windows(2) {
        assert!(w[0].end_line < w[1].start_line);
    }
}

#[test]
fn test_golden_rattle_antt_comply_checks_exact_counts() {
    let dir = fixture_dir();
    assert!(is_rattle_project(&dir));

    // CB-1060: ?goal and {! pending !} (get_elem? and use M.{!} excluded)
    let holes = detect_cb1060_antt_holes(&dir);
    assert_eq!(holes.len(), 2);
    // Under tests/fixtures/, severity is Info per test-fixture policy
    assert!(holes.iter().all(|v| v.severity == Severity::Info));

    // CB-1061: unaudited_ax only (allowed_ax in antt-project.json, «axiom» excluded)
    let axioms = detect_cb1061_antt_axioms(&dir);
    assert_eq!(axioms.len(), 1);
    assert!(axioms[0].description.contains("unaudited_ax"));

    // CB-1062: proved = False + unproved = ["with_todo"] on aliased rlib
    let bazel = detect_cb1062_bazel_proof_bypasses(&dir);
    assert_eq!(bazel.len(), 2);

    // CB-1063: extern "C" { ... } + asm fn (verified_abi_fn excluded)
    let ffi = detect_cb1063_rattle_ffi_axioms(&dir);
    assert_eq!(ffi.len(), 2);

    // CB-1065: todo!() only (allowed_panic has panics_only_if)
    let panics = detect_cb1065_rattle_panic_escapes(&dir);
    assert_eq!(panics.len(), 1);

    // CB-1066: non-empty native-extensions
    let native = detect_cb1066_antt_native_extensions(&dir);
    assert_eq!(native.len(), 1);
}
