#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Zero-allocation ASCII byte pre-scanner inspired by Rattle's `glance.rt` (#2570).
//!
//! Conservatively checks whether raw source bytes may contain any keyword from a
//! closed ASCII set (case-insensitive). A `false` result is a sound proof that no
//! downstream comment/AST rule matching only those keywords can fire, allowing the
//! caller to skip line-by-line comment scanning or full AST parsing.

/// Build a 256-entry lookup table marking ASCII first bytes (both cases) of `needles_lower`.
fn first_byte_table(needles_lower: &[&[u8]]) -> [bool; 256] {
    let mut table = [false; 256];
    for needle in needles_lower {
        if let Some(&b) = needle.first() {
            table[b.to_ascii_lowercase() as usize] = true;
            table[b.to_ascii_uppercase() as usize] = true;
        }
    }
    table
}

fn matches_ci_at(haystack: &[u8], pos: usize, needle_lower: &[u8]) -> bool {
    let Some(slice) = haystack.get(pos..pos + needle_lower.len()) else {
        return false;
    };
    slice
        .iter()
        .zip(needle_lower.iter())
        .all(|(&a, &b)| a.to_ascii_lowercase() == b)
}

/// Zero-allocation conservative ASCII case-insensitive substring pre-scan.
///
/// Returns `true` iff any needle in `needles_lower` (all lowercase ASCII) appears
/// anywhere in `haystack`. Guaranteed strict superset (0 false negatives).
#[must_use]
pub fn may_contain_any_ascii_ci(haystack: &[u8], needles_lower: &[&[u8]]) -> bool {
    if needles_lower.is_empty() || haystack.is_empty() {
        return false;
    }
    let starts = first_byte_table(needles_lower);
    for (idx, &byte) in haystack.iter().enumerate() {
        if !starts[byte as usize] {
            continue;
        }
        if needles_lower
            .iter()
            .any(|needle| matches_ci_at(haystack, idx, needle))
        {
            return true;
        }
    }
    false
}

/// Closed lowercase keyword set for `satd_detector` strict mode (`MarkerMode::Strict`).
pub const SATD_STRICT_KEYWORDS: &[&[u8]] = &[b"todo", b"fixme", b"hack", b"xxx", b"bug"];

/// Closed lowercase keyword superset for `satd_detector` standard mode (`MARKERS` + `admission_phrases`).
pub const SATD_STANDARD_KEYWORDS: &[&[u8]] = &[
    b"security",
    b"fixme",
    b"bug",
    b"broken",
    b"hack",
    b"kludge",
    b"xxx",
    b"technical debt",
    b"techdebt",
    b"wip",
    b"todo",
    b"refactor",
    b"optimize",
    b"workaround",
    b"smell",
    b"temporary",
    b"performance",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::satd_detector::SATDDetector;
    use std::path::Path;

    #[test]
    fn test_glance_empty_and_clean_skip() {
        assert!(!may_contain_any_ascii_ci(b"", SATD_STRICT_KEYWORDS));
        assert!(!may_contain_any_ascii_ci(
            b"fn add(a: i32, b: i32) -> i32 { a + b }\n",
            SATD_STRICT_KEYWORDS
        ));
        assert!(may_contain_any_ascii_ci(
            b"// Fixme: edge case\n",
            SATD_STRICT_KEYWORDS
        ));
    }

    #[test]
    fn test_glance_satd_strict_superset_zero_false_negatives() {
        // Differential test across real files in src/utils/ proving pre-scan NEVER drops a real SATD hit.
        let strict = SATDDetector::new_strict();
        let standard = SATDDetector::new();
        let utils_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/utils");
        let mut checked = 0usize;
        for entry in std::fs::read_dir(&utils_dir)
            .expect("read src/utils")
            .flatten()
        {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).expect("read rs");
            let strict_hits = strict
                .extract_from_content_with_tests(&src, &path, true)
                .expect("strict extract");
            if !strict_hits.is_empty() {
                assert!(
                    may_contain_any_ascii_ci(src.as_bytes(), SATD_STRICT_KEYWORDS),
                    "false negative on strict SATD in {}",
                    path.display()
                );
            }
            let std_hits = standard
                .extract_from_content_with_tests(&src, &path, true)
                .expect("standard extract");
            if !std_hits.is_empty() {
                assert!(
                    may_contain_any_ascii_ci(src.as_bytes(), SATD_STANDARD_KEYWORDS),
                    "false negative on standard SATD in {}",
                    path.display()
                );
            }
            checked += 1;
        }
        assert!(
            checked >= 5,
            "anti-vacuity: expected >=5 files in src/utils"
        );
    }
}
