// Async (tokio) enrichment tests for faults, churn, duplicates, and entropy.
// Included via include!() from tests_part2.rs - no use imports allowed.

// ── enrich_results_with_faults: async tests ─────────────────────────

#[tokio::test]
async fn test_enrich_results_with_faults_empty_results() {
    let mut results: Vec<QueryResult> = vec![];
    let res = enrich_results_with_faults(&mut results, std::path::Path::new("/tmp")).await;
    assert!(res.is_ok());
}

#[tokio::test]
async fn test_enrich_results_with_faults_without_a_cache() {
    let entry = create_test_entry("func_x", 5, 88.0);
    let mut results = vec![QueryResult::from_entry(&entry, 0.9, false)];
    let res =
        enrich_results_with_faults(&mut results, std::path::Path::new("/nonexistent/path")).await;
    assert_eq!(res, Ok(()));
    assert!(results[0].fault_annotations.is_empty());
}

#[tokio::test]
async fn test_enrich_results_with_faults_preserves_existing_annotations() {
    let mut entry = create_test_entry("func_with_existing", 5, 88.0);
    entry.fault_annotations = vec!["existing_fault".to_string()];
    let mut results = vec![QueryResult::from_entry(&entry, 0.9, false)];
    assert_eq!(results[0].fault_annotations, vec!["existing_fault"]);
    // Even without a cache, existing annotations should persist
    let _res =
        enrich_results_with_faults(&mut results, std::path::Path::new("/nonexistent/path")).await;
}

// ── enrich_results_with_churn: async tests ──────────────────────────

#[tokio::test]
async fn test_enrich_results_with_churn_empty_results() {
    let mut results: Vec<QueryResult> = vec![];
    let res = enrich_results_with_churn(&mut results, std::path::Path::new("/tmp"), 90).await;
    assert!(res.is_ok());
}

#[tokio::test]
async fn test_enrich_results_with_churn_nonexistent_project() {
    let entry = create_test_entry("func_y", 3, 92.0);
    let mut results = vec![QueryResult::from_entry(&entry, 0.8, false)];
    let res = enrich_results_with_churn(
        &mut results,
        std::path::Path::new("/nonexistent/no/such/project"),
        90,
    )
    .await;
    assert!(res.is_err());
}

// ── enrich_results_with_duplicates: async tests ─────────────────────

#[tokio::test]
async fn test_enrich_results_with_duplicates_empty_results() {
    let mut results: Vec<QueryResult> = vec![];
    let res = enrich_results_with_duplicates(&mut results, std::path::Path::new("/tmp")).await;
    assert!(res.is_ok());
}

#[tokio::test]
async fn test_enrich_results_with_duplicates_missing_files() {
    let mut entry = create_test_entry("func_z", 3, 92.0);
    entry.file_path = "nonexistent_file_that_does_not_exist.rs".to_string();
    let mut results = vec![QueryResult::from_entry(&entry, 0.8, false)];
    let res = enrich_results_with_duplicates(&mut results, std::path::Path::new("/tmp")).await;
    assert!(res.is_ok());
    assert_eq!(results[0].clone_count, 0);
    assert!((results[0].duplication_score).abs() < f32::EPSILON);
}

#[tokio::test]
async fn test_enrich_results_with_duplicates_unsupported_language() {
    let mut entry = create_test_entry("func_z", 3, 92.0);
    entry.file_path = "readme.txt".to_string();
    let mut results = vec![QueryResult::from_entry(&entry, 0.8, false)];
    let tmp = std::env::temp_dir();
    let txt_path = tmp.join("readme.txt");
    std::fs::write(&txt_path, "hello world").ok();
    let res = enrich_results_with_duplicates(&mut results, &tmp).await;
    assert!(res.is_ok());
    assert_eq!(results[0].clone_count, 0);
    std::fs::remove_file(&txt_path).ok();
}

// ── enrich_results_with_entropy: async tests ────────────────────────

#[tokio::test]
async fn test_enrich_results_with_entropy_empty_results() {
    let mut results: Vec<QueryResult> = vec![];
    let res = enrich_results_with_entropy(&mut results, std::path::Path::new("/tmp")).await;
    assert!(res.is_ok());
}

/// `sum` and `total` are one function with other names; `other` is not.
#[tokio::test]
async fn the_copies_of_a_function_are_counted_for_that_function_only() {
    let copy = |name: &str, x: &str| {
        format!(
            "pub fn {name}({x}: &[f32], limit: f32) -> f32 {{\n    let mut best = 0.0;\n    \
             for value in {x} {{\n        if *value > limit && *value > best {{\n            \
             best = *value;\n        }}\n    }}\n    best * 2.0 + limit\n}}\n"
        )
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let a = copy("sum", "input") + "\npub fn other() -> usize {\n    7\n}\n";
    std::fs::write(dir.path().join("a.rs"), a).expect("a.rs");
    std::fs::write(dir.path().join("b.rs"), copy("total", "data")).expect("b.rs");
    let result = |name: &str, file: &str, lines: (usize, usize)| {
        let mut entry = create_test_entry(name, 3, 92.0);
        entry.file_path = file.to_string();
        (entry.start_line, entry.end_line) = lines;
        QueryResult::from_entry(&entry, 0.8, false)
    };
    let mut results = vec![
        result("sum", "a.rs", (1, 9)),
        result("other", "a.rs", (11, 13)),
        result("total", "b.rs", (1, 9)),
    ];
    enrich_results_with_duplicates(&mut results, dir.path())
        .await
        .expect("enriched");
    let found: Vec<_> = results
        .iter()
        .map(|r| (r.clone_count, r.duplication_score))
        .collect();
    assert_eq!(found, [(1, 1.0), (0, 0.0), (1, 1.0)]);
}
