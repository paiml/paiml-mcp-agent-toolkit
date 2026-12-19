#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Flagged `aprender_rag::fusion::FusionStrategy::RRF` integration for `pmat query --rank-fusion rrf` (`#2519`).

use crate::services::agent_context::QueryResult;
use std::sync::atomic::{AtomicBool, Ordering};

static USE_APRENDER_RAG_RRF: AtomicBool = AtomicBool::new(false);

/// Enable or disable `aprender_rag::FusionStrategy::RRF` for hybrid rank fusion.
pub fn set_use_aprender_rag_rrf(enabled: bool) {
    USE_APRENDER_RAG_RRF.store(enabled, Ordering::Relaxed);
}

/// Return `true` when `--rank-fusion rrf` is active.
#[must_use]
pub fn use_aprender_rag_rrf() -> bool {
    USE_APRENDER_RAG_RRF.load(Ordering::Relaxed)
}

/// Apply `--rank-fusion` CLI flag, returning the effective `search_mode`.
#[must_use]
pub fn apply_rank_fusion_flag(
    rank_fusion: Option<&str>,
    search_mode: Option<String>,
) -> Option<String> {
    let use_rrf = rank_fusion == Some("rrf");
    set_use_aprender_rag_rrf(use_rrf);
    if use_rrf {
        search_mode.or_else(|| Some("hybrid".to_string()))
    } else {
        search_mode
    }
}

/// Fuse lexical and semantic ranked lists using `aprender_rag::fusion::FusionStrategy::RRF { k: 60.0 }`.
#[cfg(feature = "aprender-rag")]
#[must_use]
pub fn fuse_aprender_rag_rrf(
    lexical: Vec<QueryResult>,
    semantic: Vec<QueryResult>,
    limit: usize,
) -> Vec<QueryResult> {
    use aprender_rag::{ChunkId, FusionStrategy};
    use std::collections::HashMap;

    let mut key_to_id: HashMap<(String, String), ChunkId> = HashMap::new();
    let mut id_to_result: HashMap<ChunkId, QueryResult> = HashMap::new();

    let mut sparse_pairs = Vec::with_capacity(lexical.len());
    for result in lexical {
        let key = (result.file_path.clone(), result.function_name.clone());
        let id = *key_to_id.entry(key).or_default();
        sparse_pairs.push((id, result.relevance_score));
        id_to_result.entry(id).or_insert(result);
    }

    let mut dense_pairs = Vec::with_capacity(semantic.len());
    for result in semantic {
        let key = (result.file_path.clone(), result.function_name.clone());
        let id = *key_to_id.entry(key).or_default();
        dense_pairs.push((id, result.relevance_score));
        id_to_result.entry(id).or_insert(result);
    }

    let strategy = FusionStrategy::RRF { k: 60.0 };
    let fused = strategy.fuse(&dense_pairs, &sparse_pairs);

    fused
        .into_iter()
        .take(limit)
        .filter_map(|(id, score)| {
            let mut r = id_to_result.remove(&id)?;
            r.relevance_score = score;
            Some(r)
        })
        .collect()
}

/// Fallback when compiled without the `aprender-rag` feature.
#[cfg(not(feature = "aprender-rag"))]
#[must_use]
pub fn fuse_aprender_rag_rrf(
    lexical: Vec<QueryResult>,
    semantic: Vec<QueryResult>,
    limit: usize,
) -> Vec<QueryResult> {
    super::rrf_fuse(lexical, semantic, limit)
}

#[cfg(all(test, feature = "aprender-rag"))]
mod tests {
    use super::*;

    fn mk_result(file: &str, name: &str, score: f32) -> QueryResult {
        QueryResult {
            file_path: file.to_string(),
            function_name: name.to_string(),
            signature: format!("pub fn {name}()"),
            definition_type: "function".to_string(),
            doc_comment: None,
            start_line: 1,
            end_line: 10,
            language: "Rust".to_string(),
            tdg_score: 0.0,
            tdg_grade: "A".to_string(),
            complexity: 1,
            big_o: "O(1)".to_string(),
            satd_count: 0,
            loc: 10,
            relevance_score: score,
            source: None,
            calls: Vec::new(),
            called_by: Vec::new(),
            pagerank: 0.0,
            in_degree: 0,
            out_degree: 0,
            commit_count: 0,
            churn_score: 0.0,
            clone_count: 0,
            duplication_score: 0.0,
            pattern_diversity: 0.0,
            fault_annotations: Vec::new(),
            line_coverage_pct: 0.0,
            lines_covered: 0,
            lines_total: 0,
            missed_lines: 0,
            impact_score: 0.0,
            coverage_status: String::new(),
            coverage_diff: 0.0,
            coverage_exclusion: Default::default(),
            coverage_excluded: false,
            cross_project_callers: 0,
            io_classification: String::new(),
            io_patterns: Vec::new(),
            suggested_module: String::new(),
            contract_level: None,
            contract_equation: None,
        }
    }

    /// Frozen-corpus ranking-parity report (#2519): verifies that
    /// `aprender_rag::FusionStrategy::RRF { k: 60.0 }` matches hand-rolled
    /// `rrf_fuse` on a frozen 6-function corpus with distinct combined scores.
    #[test]
    fn frozen_corpus_aprender_rag_rrf_matches_hand_rolled_rrf_parity() {
        let lexical = vec![
            mk_result("src/a.rs", "alpha", 0.95),
            mk_result("src/b.rs", "beta", 0.85),
            mk_result("src/c.rs", "gamma", 0.70),
            mk_result("src/d.rs", "delta", 0.50),
        ];
        let semantic = vec![
            mk_result("src/b.rs", "beta", 0.99),
            mk_result("src/e.rs", "epsilon", 0.80),
            mk_result("src/a.rs", "alpha", 0.75),
            mk_result("src/f.rs", "zeta", 0.40),
        ];

        let baseline = super::super::rrf_fuse(lexical.clone(), semantic.clone(), 4);
        let rag_fused = fuse_aprender_rag_rrf(lexical, semantic, 4);

        let base_top2: Vec<&str> = baseline
            .iter()
            .take(2)
            .map(|r| r.function_name.as_str())
            .collect();
        let rag_top2: Vec<&str> = rag_fused
            .iter()
            .take(2)
            .map(|r| r.function_name.as_str())
            .collect();
        assert_eq!(
            base_top2, rag_top2,
            "top-2 overlap ranking must match exactly"
        );
        assert_eq!(rag_top2, vec!["beta", "alpha"]);
        for (a, b) in baseline.iter().take(2).zip(rag_fused.iter().take(2)) {
            assert!(
                (a.relevance_score - b.relevance_score).abs() < 1e-6,
                "RRF score delta exceeded 1e-6: {} vs {}",
                a.relevance_score,
                b.relevance_score
            );
        }
    }
}
