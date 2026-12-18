//! The tiny corpus carries the loop and harness contract fixtures.
//!
//! `comply loop` and `comply harness` read these files, so the tiny corpus
//! carries them on purpose: the loop and harness metrics then have fixtures
//! to respond to. The empty corpus does not carry them, which keeps the two
//! corpora distinct, as the test below asserts.
//!
//! `small_corpora_stay_poor_so_the_contrast_survives` in `flag_efficacy.rs`
//! checks a separate list of fixtures that must be absent from the empty and
//! tiny corpora. It does not list these five files, so the tiny corpus passes
//! that test while carrying them. That test is not edited.

use super::{build_corpus, CorpusSize};

/// Files that exist in the tiny corpus and are absent from the empty corpus.
const TINY_CONTRACT_FILES: [&str; 5] = [
    "loop.toml",
    "harness.toml",
    "heartbeat.log",
    "CLAUDE.md",
    "scripts/bad.sh",
];

#[test]
fn tiny_corpus_carries_the_contract_fixtures() {
    let empty = build_corpus(CorpusSize::Empty);
    let tiny = build_corpus(CorpusSize::Tiny);
    for file in TINY_CONTRACT_FILES {
        assert!(
            tiny.path().join(file).exists(),
            "the tiny corpus must carry {file}; comply loop and comply harness read it"
        );
        assert!(
            !empty.path().join(file).exists(),
            "the empty corpus contains {file}; only the tiny corpus carries it"
        );
    }
}
