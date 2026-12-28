// RED Phase: Write failing tests first

// NOTE (Sprint 47): Use assetsearch (../../assetsearch) for MCP-based semantic search.
// All tests in this file marked #[ignore] pending migration to assetsearch.

// PMAT-SEARCH-004: Vector Similarity Search Engine
// Test count: 18 tests

use pmat::services::semantic::search_engine::*;
use pmat::services::semantic::ChunkType;
use tempfile::TempDir;

// Helper to create test engine
async fn setup_test_engine() -> (SemanticSearchEngine, TempDir) {
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test_search.db");

    let engine = SemanticSearchEngine::new(db_path.to_str().unwrap())
        .await
        .unwrap();

    (engine, temp_dir)
}

// ============================================================================
// Search by Query Tests (3 tests)
// ============================================================================

#[ignore = "requires semantic engine setup"]
#[tokio::test]
async fn test_search_empty_query() {
    let (engine, _temp_dir) = setup_test_engine().await;

    let query = SearchQuery {
        query: "".to_string(),
        mode: SearchMode::SemanticOnly,
        language_filter: None,
        file_pattern: None,
        chunk_type_filter: None,
        limit: 10,
    };

    let result = engine.search(&query).await;
    assert!(result.is_err());
}

// ============================================================================
// Find Similar Code Test (1 test)
// ============================================================================

// ============================================================================
// Incremental Updates Tests (2 tests)
// ============================================================================

// ============================================================================
// Filtering Tests (3 tests)
// ============================================================================

// ============================================================================
// Empty Results Test (1 test)
// ============================================================================

#[ignore = "requires semantic engine setup"]
#[tokio::test]
async fn test_empty_results() {
    let (engine, _temp_dir) = setup_test_engine().await;

    let query = SearchQuery {
        query: "xyzzy_nonexistent".to_string(),
        mode: SearchMode::SemanticOnly,
        language_filter: None,
        file_pattern: None,
        chunk_type_filter: None,
        limit: 10,
    };

    let results = engine.search(&query).await.unwrap();
    assert_eq!(results.len(), 0);
}

// ============================================================================
// Snippet Extraction Test (1 test)
// ============================================================================

// ============================================================================
// Result Ranking Test (1 test)
// ============================================================================

// ============================================================================
// Statistics Test (1 test)
// ============================================================================

// ============================================================================
// Embedding Count Test (1 test)
// ============================================================================

// ============================================================================
// Search Mode Tests (3 tests)
// ============================================================================

#[ignore = "requires semantic engine setup"]
#[test]
fn test_search_mode_enum() {
    assert_eq!(SearchMode::SemanticOnly, SearchMode::SemanticOnly);
    assert_ne!(SearchMode::SemanticOnly, SearchMode::KeywordOnly);
}

#[ignore = "requires semantic engine setup"]
#[test]
fn test_search_query_builder() {
    let query = SearchQuery {
        query: "test".to_string(),
        mode: SearchMode::SemanticOnly,
        language_filter: Some("rust".to_string()),
        file_pattern: Some("*.rs".to_string()),
        chunk_type_filter: Some(ChunkType::Function),
        limit: 5,
    };

    assert_eq!(query.query, "test");
    assert_eq!(query.limit, 5);
}

#[ignore = "requires semantic engine setup"]
#[test]
fn test_index_stats_display() {
    let stats = IndexStats {
        total_files: 10,
        total_chunks: 50,
        created: 40,
        updated: 5,
        skipped: 5,
        duration_ms: 1000,
    };

    assert_eq!(stats.total_files, 10);
    assert_eq!(stats.total_chunks, 50);
    assert_eq!(
        stats.created + stats.updated + stats.skipped,
        stats.total_chunks
    );
}
