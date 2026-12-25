// Tests for SemanticSearchEngine
// Extracted from search_engine.rs for modularity

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_language() {
        assert_eq!(
            SemanticSearchEngine::detect_language(Path::new("test.rs")),
            Some(Language::Rust)
        );
        assert_eq!(
            SemanticSearchEngine::detect_language(Path::new("test.py")),
            Some(Language::Python)
        );
        assert_eq!(
            SemanticSearchEngine::detect_language(Path::new("test.txt")),
            None
        );
    }

    #[test]
    fn test_matches_pattern() {
        assert!(SemanticSearchEngine::matches_pattern("src/main.rs", "*.rs"));
        assert!(!SemanticSearchEngine::matches_pattern(
            "src/main.rs",
            "*.py"
        ));
        assert!(SemanticSearchEngine::matches_pattern(
            "src/utils/math.rs",
            "utils"
        ));
    }

    #[test]
    fn test_local_embedder_basic() {
        let embedder = LocalEmbedder::new();

        // Fit on some documents
        let docs = vec![
            "function hello world".to_string(),
            "struct data type".to_string(),
            "impl trait method".to_string(),
        ];

        embedder.fit(&docs).unwrap();

        // Generate embedding
        let embedding = embedder.embed("hello function").unwrap();
        assert!(!embedding.is_empty());

        // Check normalization (should be unit vector)
        let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 0.01 || norm == 0.0);
    }

    async fn best(engine: &SemanticSearchEngine, text: &str) -> SearchResult {
        let query = SearchQuery {
            query: text.to_string(),
            mode: SearchMode::SemanticOnly,
            language_filter: None,
            file_pattern: None,
            chunk_type_filter: None,
            limit: 3,
        };
        engine.search(&query).await.expect("test").remove(0)
    }

    /// GH-2724: in a new process every result had the score 0.0, in the order of the index.
    #[tokio::test]
    async fn a_new_process_finds_the_function_and_sees_a_change() {
        let dir = tempfile::tempdir().expect("test");
        let (db, source) = (dir.path().join("e.db"), dir.path().join("a.rs"));
        let db = db.to_str().expect("test");
        let code = "fn usage() {}\nfn read_file(path: &str) -> String { path.into() }\n\
                    fn add_numbers(two: i32) -> i32 { two + 2 }\nfn mulNumbers(a: i32) -> i32 { a * 2 }\n";
        std::fs::write(&source, code).expect("test");
        let first = SemanticSearchEngine::new(db).await.expect("test");
        assert_eq!(first.index_directory(dir.path()).await.unwrap().created, 4);
        first.save().await.expect("test");

        let second = SemanticSearchEngine::new(db).await.expect("test");
        let found = best(&second, "add two numbers").await;
        assert_eq!(found.chunk_name, "add_numbers");
        assert!(found.similarity_score > 0.3, "{}", found.similarity_score);
        assert_eq!(best(&second, "mul").await.chunk_name, "mulNumbers");
        assert_eq!(
            second
                .index_directory(dir.path())
                .await
                .expect("test")
                .skipped,
            4
        );

        let code = format!("// moved\n{}", code.replace("two + 2", "parse_header(two)"));
        std::fs::write(&source, code).expect("test");
        assert_eq!(
            second
                .index_directory(dir.path())
                .await
                .expect("test")
                .updated,
            4
        );
        let found = best(&second, "parse header").await;
        assert_eq!(
            (found.chunk_name.as_str(), found.start_line),
            ("add_numbers", 4)
        );
        assert_eq!(second.entry_count().await.expect("test"), 4);

        // The file of 3.75.1: a list, without the statistics. It has to be built again.
        std::fs::write(db, "[]").expect("test");
        let old = SemanticSearchEngine::new(db).await.expect("test");
        assert_eq!(old.entry_count().await.expect("test"), 0);
    }

    /// GH-2724: `embed sync` and then `embed sync -p "$PWD"` had every function twice.
    #[tokio::test]
    async fn one_file_with_two_spellings_is_indexed_once() {
        let dir = tempfile::tempdir().expect("test");
        let folder = dir.path().canonicalize().expect("test");
        std::fs::create_dir(folder.join("sub")).expect("test");
        std::fs::write(folder.join("a.rs"), "fn one() {}\nfn two() {}\n").expect("test");
        let db = folder.join("e.db");
        let engine = SemanticSearchEngine::new(db.to_str().expect("test"))
            .await
            .expect("test");

        let first = engine.index_directory(&folder).await.expect("test");
        assert_eq!(first.created, 2);
        let other = folder.join("sub").join("..");
        let again = engine.index_directory(&other).await.expect("test");
        assert_eq!((again.created, again.skipped), (0, 2));
        assert_eq!(engine.entry_count().await.expect("test"), 2);
    }

    #[test]
    fn test_local_embedder_empty() {
        let embedder = LocalEmbedder::new();
        let embedding = embedder.embed("test");
        // Should not panic, returns default embedding
        assert!(embedding.is_ok());
    }
}
