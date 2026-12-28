// RRF fusion tests
// Included from rrf_fusion.rs — shares parent module scope (no `use` imports here)

#[cfg(test)]
mod tests {
    use super::*;

    fn make_doc(id: &str, score: f32) -> RankedDocument {
        RankedDocument {
            id: id.to_string(),
            original_score: score,
        }
    }

    #[test]
    fn test_rrf_basic_fusion() {
        let fusion = RrfFusion::new();

        let code_results = vec![
            make_doc("func_a", 0.9),
            make_doc("func_b", 0.8),
            make_doc("func_c", 0.7),
        ];

        let git_results = vec![
            make_doc("func_b", 0.95), // Higher in git
            make_doc("func_a", 0.85),
            make_doc("func_d", 0.75), // Only in git
        ];

        let results = fusion.fuse(vec![("code", code_results), ("git", git_results)], 10);

        // func_a and func_b should rank highest (present in both)
        assert!(!results.is_empty());

        // Documents in both lists should have higher scores
        let top_ids: Vec<&str> = results.iter().take(2).map(|r| r.id.as_str()).collect();
        assert!(top_ids.contains(&"func_a") || top_ids.contains(&"func_b"));
    }

    #[test]
    fn test_rrf_single_source() {
        let fusion = RrfFusion::new();

        let code_results = vec![make_doc("func_a", 0.9), make_doc("func_b", 0.8)];

        let results = fusion.fuse(vec![("code", code_results)], 10);

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id, "func_a"); // Highest ranked
        assert_eq!(results[1].id, "func_b");
    }

    #[test]
    fn test_rrf_empty_lists() {
        let fusion = RrfFusion::new();

        let results = fusion.fuse(vec![], 10);
        assert!(results.is_empty());

        let results = fusion.fuse(vec![("code", vec![])], 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_rrf_respects_limit() {
        let fusion = RrfFusion::new();

        let code_results: Vec<RankedDocument> = (0..20)
            .map(|i| make_doc(&format!("func_{}", i), 1.0 - i as f32 * 0.01))
            .collect();

        let results = fusion.fuse(vec![("code", code_results)], 5);

        assert_eq!(results.len(), 5);
    }

    // Test that RRF with only irrelevant git results doesn't catastrophically fail
    #[test]
    fn test_rrf_with_noisy_secondary_source() {
        let fusion = RrfFusion::new();

        // Code search has the target at rank 1
        let primary = vec![make_doc("target", 0.9), make_doc("other", 0.8)];

        // Git has only noise (no overlap with code results)
        let git_results = vec![make_doc("noise1", 0.95), make_doc("noise2", 0.90)];

        let fused = fusion.fuse(vec![("code", primary.clone()), ("git", git_results)], 10);

        // Target should still be in results (RRF doesn't remove documents)
        let has_target = fused.iter().any(|r| r.id == "target");
        assert!(has_target, "Target should still appear in fused results");

        // Target should be in top 3 even with noise
        let target_rank = fused.iter().position(|r| r.id == "target").unwrap();
        assert!(
            target_rank <= 2,
            "Target should remain in top 3 despite noise, got rank {}",
            target_rank + 1
        );
    }

    #[test]
    fn test_rrf_default_trait() {
        let fusion = RrfFusion::default();
        // default should use k=60
        let results = fusion.fuse(vec![("code", vec![make_doc("a", 0.9)])], 10);
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn test_primary_source_selection() {
        let fusion = RrfFusion::new();

        // Code has higher score for func_a
        let code_results = vec![make_doc("func_a", 0.9)];
        let git_results = vec![make_doc("func_a", 0.3)];

        let results = fusion.fuse(vec![("code", code_results), ("git", git_results)], 10);

        assert_eq!(results[0].primary_source, "code");
    }
}
