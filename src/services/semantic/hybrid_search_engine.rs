// HybridSearchEngine implementation methods
// Contains: constructor, search dispatch, keyword/vector/hybrid search,
// result merging with RRF, filtering, and utility functions.

/// File, name, first and last line of the function around a match
type EnclosingFunction = (String, String, usize, usize);

impl HybridSearchEngine {
    /// Create new hybrid search engine with local embeddings
    ///
    /// # Arguments
    /// * `db_path` - Vector database path
    /// * `search_root` - Root directory for keyword search
    ///
    /// # Note
    /// Uses pure Rust TF-IDF embeddings via aprender.
    /// No external API keys or internet connection required.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn new(db_path: &str, search_root: &Path) -> Result<Self, String> {
        let semantic_engine = SemanticSearchEngine::new(db_path).await?;

        Ok(Self {
            semantic_engine: Arc::new(semantic_engine),
            search_root: search_root.to_path_buf(),
        })
    }

    /// Search using hybrid mode
    ///
    /// # Arguments
    /// * `query` - Search query
    ///
    /// # Returns
    /// Ranked hybrid search results
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn search(
        &self,
        query: &HybridSearchQuery,
    ) -> Result<Vec<HybridSearchResult>, String> {
        if query.query.trim().is_empty() {
            return Err("Query cannot be empty".to_string());
        }

        match query.mode {
            HybridSearchMode::KeywordOnly => self.keyword_only_search(query).await,
            HybridSearchMode::VectorOnly => self.vector_only_search(query).await,
            HybridSearchMode::Hybrid => self.hybrid_search(query).await,
        }
    }

    /// Keyword-only search using ripgrep
    async fn keyword_only_search(
        &self,
        query: &HybridSearchQuery,
    ) -> Result<Vec<HybridSearchResult>, String> {
        let matches = self.keyword_search(&query.query, query.limit * 2).await?;

        let mut results: Vec<HybridSearchResult> = matches
            .into_iter()
            .enumerate()
            .map(|(rank, m)| {
                let keyword_score = Self::compute_rrf_score(rank + 1, 60);

                HybridSearchResult {
                    file_path: m.file_path.clone(),
                    chunk_name: Self::extract_chunk_name(&m.content),
                    chunk_type: "file".to_string(),
                    language: Self::detect_language(&m.file_path),
                    start_line: m.line_number,
                    end_line: m.line_number,
                    keyword_score,
                    vector_score: 0.0,
                    hybrid_score: keyword_score,
                    snippet: Self::truncate(&m.content, 200),
                }
            })
            .collect();

        // Apply filters
        results = Self::apply_filters(results, query);
        results.truncate(query.limit);

        Ok(results)
    }

    /// Vector-only search using semantic engine
    async fn vector_only_search(
        &self,
        query: &HybridSearchQuery,
    ) -> Result<Vec<HybridSearchResult>, String> {
        let semantic_query = SearchQuery {
            query: query.query.clone(),
            mode: super::SearchMode::SemanticOnly,
            language_filter: query.language_filter.clone(),
            file_pattern: query.file_pattern.clone(),
            chunk_type_filter: None,
            limit: query.limit,
        };

        let semantic_results = self.semantic_engine.search(&semantic_query).await?;

        let results = semantic_results
            .into_iter()
            .map(|r| HybridSearchResult {
                file_path: r.file_path,
                chunk_name: r.chunk_name,
                chunk_type: r.chunk_type,
                language: r.language,
                start_line: r.start_line,
                end_line: r.end_line,
                keyword_score: 0.0,
                vector_score: r.similarity_score,
                hybrid_score: r.similarity_score,
                snippet: r.snippet,
            })
            .collect();

        Ok(results)
    }

    /// Hybrid search combining keyword and vector results with RRF
    async fn hybrid_search(
        &self,
        query: &HybridSearchQuery,
    ) -> Result<Vec<HybridSearchResult>, String> {
        // Run both searches in parallel
        let keyword_matches = self.keyword_search(&query.query, query.limit * 2).await?;

        let semantic_query = SearchQuery {
            query: query.query.clone(),
            mode: super::SearchMode::SemanticOnly,
            language_filter: query.language_filter.clone(),
            file_pattern: query.file_pattern.clone(),
            chunk_type_filter: None,
            limit: query.limit * 2,
        };

        let semantic_results = self.semantic_engine.search(&semantic_query).await?;

        // Merge results using RRF
        let mut keyword_rows = Vec::with_capacity(keyword_matches.len());
        for found in keyword_matches {
            let chunk = self.semantic_engine.chunk_at(&found.file_path, found.line_number).await?;
            keyword_rows.push((found, chunk));
        }
        let merged = self.merge_results(
            keyword_rows,
            semantic_results,
            (query.keyword_weight, query.vector_weight),
        );

        // Apply filters and limit
        let mut filtered = Self::apply_filters(merged, query);
        filtered.truncate(query.limit);

        Ok(filtered)
    }

    /// Keyword search using ripgrep, or the built-in scan when `rg` is not installed
    async fn keyword_search(&self, query: &str, limit: usize) -> Result<Vec<KeywordMatch>, String> {
        let output = match Command::new("rg")
            .arg("--line-number")
            .arg("--no-heading")
            .arg("--max-count")
            .arg(limit.to_string())
            .arg(query)
            .arg(&self.search_root)
            .output()
        {
            Ok(output) => output,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Self::builtin_keyword_search(&self.search_root, query, limit);
            }
            Err(e) => return Err(format!("Failed to run ripgrep: {e}")),
        };

        // No matches is exit code 1 with empty output, which parses to an empty list.
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .take(limit)
            .filter_map(Self::parse_ripgrep_line)
            .collect())
    }

    /// One `path:line_number:content` line of ripgrep output.
    fn parse_ripgrep_line(line: &str) -> Option<KeywordMatch> {
        let mut parts = line.splitn(3, ':');
        let (path, number, content) = (parts.next()?, parts.next()?, parts.next()?);
        Some(KeywordMatch {
            file_path: path.to_string(),
            line_number: number.parse().ok()?,
            content: content.to_string(),
        })
    }

    /// Keyword search without ripgrep: a sorted walk that matches `query` as a regex.
    ///
    /// Skips hidden entries, symlinks, special files, `target`, `node_modules` and non-UTF-8 files.
    /// Unlike ripgrep it does not read `.gitignore`.
    fn builtin_keyword_search(
        root: &Path,
        query: &str,
        limit: usize,
    ) -> Result<Vec<KeywordMatch>, String> {
        let pattern =
            regex::Regex::new(query).map_err(|e| format!("Invalid search pattern: {e}"))?;
        let mut matches = Vec::new();
        let mut pending = vec![root.to_path_buf()];

        while let Some(path) = pending.pop() {
            if matches.len() >= limit {
                break;
            }
            if path.is_dir() {
                pending.extend(Self::searchable_children(&path));
                continue;
            }
            matches.extend(Self::matching_lines(&path, &pattern, limit - matches.len()));
        }

        Ok(matches)
    }

    /// The first `limit` lines of `path` that match; none when it is not readable UTF-8.
    fn matching_lines(path: &Path, pattern: &regex::Regex, limit: usize) -> Vec<KeywordMatch> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        text.lines()
            .enumerate()
            .filter(|(_, line)| pattern.is_match(line))
            .take(limit)
            .map(|(index, line)| KeywordMatch {
                file_path: path.to_string_lossy().into_owned(),
                line_number: index + 1,
                content: line.to_string(),
            })
            .collect()
    }

    /// Entries of `dir` worth searching, in reverse name order so a stack pops them sorted.
    fn searchable_children(dir: &Path) -> Vec<std::path::PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut children: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() || t.is_file()))
            .filter(|e| {
                let name = e.file_name();
                let name = name.to_string_lossy();
                !name.starts_with('.') && name != "target" && name != "node_modules"
            })
            .map(|e| e.path())
            .collect();
        children.sort_unstable_by(|a, b| b.cmp(a));
        children
    }

    /// Merge keyword and vector results using RRF
    /// Merges both lists. A line with the words belongs to the function around it, so a function is in
    /// the result once. The keys of the two lists were a line and a name, which never matched, and a
    /// function was in it twice (GH-2724).
    fn merge_results(
        &self,
        keyword_matches: Vec<(KeywordMatch, Option<EnclosingFunction>)>,
        semantic_results: Vec<SearchResult>,
        weights: (f64, f64),
    ) -> Vec<HybridSearchResult> {
        let mut result_map: HashMap<(String, usize), HybridSearchResult> = HashMap::new();

        // Add keyword results with RRF scores
        for (rank, (km, chunk)) in keyword_matches.into_iter().enumerate() {
            let keyword_score = Self::compute_rrf_score(rank + 1, 60);
            let chunk_type = if chunk.is_some() { "function" } else { "file" };
            let (file_path, chunk_name, start_line, end_line) = chunk.unwrap_or_else(|| {
                let name = Self::extract_chunk_name(&km.content);
                (km.file_path.clone(), name, km.line_number, km.line_number)
            });

            // The first match of a function has the best rank.
            result_map.entry((file_path.clone(), start_line)).or_insert_with(|| {
                HybridSearchResult {
                    language: Self::detect_language(&file_path),
                    file_path,
                    chunk_name,
                    chunk_type: chunk_type.to_string(),
                    start_line,
                    end_line,
                    keyword_score,
                    vector_score: 0.0,
                    hybrid_score: weights.0 * keyword_score,
                    snippet: Self::truncate(&km.content, 200),
                }
            });
        }

        // Add/merge vector results with RRF scores
        for (rank, sr) in semantic_results.iter().enumerate() {
            let vector_score = Self::compute_rrf_score(rank + 1, 60);
            let key = (sr.file_path.clone(), sr.start_line);

            if let Some(existing) = result_map.get_mut(&key) {
                // Merge: update vector score and recalculate hybrid
                existing.vector_score = vector_score;
                existing.chunk_type = sr.chunk_type.clone();
                existing.hybrid_score =
                    weights.0 * existing.keyword_score + weights.1 * vector_score;
            } else {
                // New entry from vector search
                result_map.insert(
                    key,
                    HybridSearchResult {
                        file_path: sr.file_path.clone(),
                        chunk_name: sr.chunk_name.clone(),
                        chunk_type: sr.chunk_type.clone(),
                        language: sr.language.clone(),
                        start_line: sr.start_line,
                        end_line: sr.end_line,
                        keyword_score: 0.0,
                        vector_score,
                        hybrid_score: weights.1 * vector_score,
                        snippet: sr.snippet.clone(),
                    },
                );
            }
        }

        // Convert to vec and sort by hybrid score
        let mut results: Vec<HybridSearchResult> = result_map.into_values().collect();
        results.sort_by(|a, b| {
            let place = |r: &HybridSearchResult| (r.file_path.clone(), r.start_line);
            b.hybrid_score.total_cmp(&a.hybrid_score).then_with(|| place(a).cmp(&place(b)))
        });

        results
    }

    /// Compute RRF score for a given rank
    ///
    /// # Arguments
    /// * `rank` - Position in result set (1-indexed)
    /// * `k` - Constant (typically 60)
    ///
    /// # Returns
    /// RRF score (higher is better)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "score_range")]
    pub fn compute_rrf_score(rank: usize, k: usize) -> f64 {
        let score = 1.0 / (k as f64 + rank as f64);
        debug_assert!(score > 0.0 && score <= 1.0, "RRF score out of range: {}", score);
        score
    }

    // Kani proofs are in the module below (outside impl block)
    }

#[cfg(kani)]
mod kani_proofs {
    use super::HybridSearchEngine;

    /// Prove: RRF score is always in (0, 1] for valid inputs.
    #[kani::proof]
    fn verify_rrf_score_bounded() {
        let rank: usize = kani::any();
        let k: usize = kani::any();
        kani::assume(k > 0 && k <= 100);
        kani::assume(rank <= 10000);
        let result = HybridSearchEngine::compute_rrf_score(rank, k);
        assert!(result > 0.0, "RRF score must be positive");
        assert!(result <= 1.0, "RRF score must not exceed 1.0");
    }

    /// Prove: RRF score decreases as rank increases (higher rank = lower score).
    #[kani::proof]
    fn verify_rrf_score_monotonic_decreasing() {
        let r1: usize = kani::any();
        let r2: usize = kani::any();
        let k: usize = kani::any();
        kani::assume(r1 < r2 && r2 <= 1000);
        kani::assume(k > 0 && k <= 100);
        let s1 = HybridSearchEngine::compute_rrf_score(r1, k);
        let s2 = HybridSearchEngine::compute_rrf_score(r2, k);
        assert!(s1 > s2, "higher rank must produce lower RRF score");
    }

    /// Prove: rank 0 with k=60 (standard) gives the maximum score.
    #[kani::proof]
    fn verify_rrf_rank_zero_maximum() {
        let k: usize = kani::any();
        kani::assume(k > 0 && k <= 100);
        let result = HybridSearchEngine::compute_rrf_score(0, k);
        assert_eq!(result, 1.0 / k as f64, "rank 0 score must equal 1/k");
    }
}

impl HybridSearchEngine {
    /// Apply filters to results
    fn apply_filters(
        results: Vec<HybridSearchResult>,
        query: &HybridSearchQuery,
    ) -> Vec<HybridSearchResult> {
        results
            .into_iter()
            .filter(|r| {
                // Language filter
                if let Some(ref lang) = query.language_filter {
                    if &r.language != lang {
                        return false;
                    }
                }

                // File pattern filter
                if let Some(ref pattern) = query.file_pattern {
                    if !Self::matches_pattern(&r.file_path, pattern) {
                        return false;
                    }
                }

                true
            })
            .collect()
    }


    /// Detect language from file path
    fn detect_language(path: &str) -> String {
        if path.ends_with(".rs") {
            "rust".to_string()
        } else if path.ends_with(".ts") || path.ends_with(".tsx") {
            "typescript".to_string()
        } else if path.ends_with(".py") {
            "python".to_string()
        } else if path.ends_with(".go") {
            "go".to_string()
        } else if path.ends_with(".c") || path.ends_with(".h") {
            "c".to_string()
        } else if path.ends_with(".cpp") || path.ends_with(".hpp") || path.ends_with(".cc") || path.ends_with(".cxx") || path.ends_with(".cu") || path.ends_with(".cuh") {
            "cpp".to_string()
        } else {
            "unknown".to_string()
        }
    }

    /// Extract chunk name from content
    fn extract_chunk_name(content: &str) -> String {
        // Simple heuristic: first word or identifier
        content
            .split_whitespace()
            .find(|s| s.chars().all(|c| c.is_alphanumeric() || c == '_'))
            .unwrap_or("unknown")
            .to_string()
    }

    /// Check if path matches pattern
    fn matches_pattern(path: &str, pattern: &str) -> bool {
        if let Some(suffix) = pattern.strip_prefix('*') {
            path.ends_with(suffix)
        } else {
            path.contains(pattern)
        }
    }

    /// Truncate string to max length
    fn truncate(s: &str, max_len: usize) -> String {
        if s.len() <= max_len {
            s.to_string()
        } else {
            format!("{}...", s.get(..max_len).unwrap_or(s))
        }
    }
}



#[cfg(test)]
impl HybridSearchEngine {
    /// Index a directory
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn index_directory(&self, path: &Path) -> Result<(), String> {
        self.semantic_engine.index_directory(path).await?;
        Ok(())
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod hybrid_search_engine_wave2_tests {
    use super::*;

    #[test]
    fn parse_ripgrep_line_reads_path_number_and_content() {
        let m = HybridSearchEngine::parse_ripgrep_line("src/a.rs:12:let x: u8 = 1;")
            .expect("a complete ripgrep line parses");
        assert_eq!(m.file_path, "src/a.rs");
        assert_eq!(m.line_number, 12);
        assert_eq!(m.content, "let x: u8 = 1;");
        for bad in ["", "src/a.rs", "src/a.rs:12", "src/a.rs:x:y"] {
            assert!(HybridSearchEngine::parse_ripgrep_line(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn builtin_keyword_search_finds_sorted_visible_matches() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        for sub in ["a", "target", "node_modules", ".hidden"] {
            std::fs::create_dir(root.join(sub)).expect("create dir");
            std::fs::write(root.join(sub).join("f.rs"), "x\nneedle_1\nneedle_2\n")
                .expect("write file");
        }
        std::fs::write(root.join("b.rs"), "needle_3\n").expect("write b.rs");
        std::fs::write(root.join("c.bin"), [0xff, 0xfe, b'n']).expect("write c.bin");

        let search = |query: &str, limit| {
            HybridSearchEngine::builtin_keyword_search(root, query, limit).map(|found| {
                found
                    .into_iter()
                    .map(|m| (m.file_path, m.line_number, m.content))
                    .collect::<Vec<_>>()
            })
        };
        let path = |name: &str| root.join(name).to_string_lossy().into_owned();
        let all = vec![
            (path("a/f.rs"), 2, "needle_1".to_string()),
            (path("a/f.rs"), 3, "needle_2".to_string()),
            (path("b.rs"), 1, "needle_3".to_string()),
        ];

        assert_eq!(search(r"needle_\d", 10), Ok(all.clone()));
        assert_eq!(search(r"needle_\d", 1), Ok(all[..1].to_vec()));
        assert_eq!(search("absent", 10), Ok(Vec::new()));
        assert!(search("needle_(", 10).is_err());
        assert!(HybridSearchEngine::searchable_children(&root.join("missing")).is_empty());
    }

    #[test]
    fn test_detect_language_extract_chunk_pattern_and_truncate() {
        assert_eq!(HybridSearchEngine::detect_language("a.rs"), "rust");
        assert_eq!(HybridSearchEngine::detect_language("a.ts"), "typescript");
        assert_eq!(HybridSearchEngine::detect_language("a.tsx"), "typescript");
        assert_eq!(HybridSearchEngine::detect_language("a.py"), "python");
        assert_eq!(HybridSearchEngine::detect_language("a.go"), "go");
        assert_eq!(HybridSearchEngine::detect_language("a.c"), "c");
        assert_eq!(HybridSearchEngine::detect_language("a.h"), "c");
        assert_eq!(HybridSearchEngine::detect_language("a.cpp"), "cpp");
        assert_eq!(HybridSearchEngine::detect_language("a.cu"), "cpp");
        assert_eq!(HybridSearchEngine::detect_language("a.txt"), "unknown");

        assert_eq!(
            HybridSearchEngine::extract_chunk_name("fn compute_sum(a: i32)"),
            "fn"
        );
        assert_eq!(HybridSearchEngine::extract_chunk_name("!!! ???"), "unknown");

        assert!(HybridSearchEngine::matches_pattern("src/main.rs", "*.rs"));
        assert!(!HybridSearchEngine::matches_pattern("src/main.py", "*.rs"));
        assert!(HybridSearchEngine::matches_pattern("src/main.rs", "main"));

        assert_eq!(HybridSearchEngine::truncate("short", 10), "short");
        assert_eq!(HybridSearchEngine::truncate("abcdefghij", 4), "abcd...");
    }

    #[tokio::test]
    async fn test_hybrid_search_engine_modes_filters_and_merge() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("vec.db");
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("mkdir src");
        std::fs::write(
            src_dir.join("alpha.rs"),
            "pub fn unique_wave2_alpha_token() -> i32 { 42 }\n",
        )
        .expect("write alpha.rs");
        std::fs::write(
            src_dir.join("beta.py"),
            "def unique_wave2_alpha_token():\n    return 42\n",
        )
        .expect("write beta.py");

        let engine = HybridSearchEngine::new(&db_path.to_string_lossy(), &src_dir)
            .await
            .expect("engine new");
        engine
            .index_directory(&src_dir)
            .await
            .expect("index directory");

        // Empty query returns Err
        let empty_q = HybridSearchQuery {
            query: "   ".to_string(),
            mode: HybridSearchMode::Hybrid,
            keyword_weight: 0.5,
            vector_weight: 0.5,
            language_filter: None,
            file_pattern: None,
            limit: 5,
        };
        assert!(engine.search(&empty_q).await.is_err());

        // KeywordOnly with language filter
        let kw_q = HybridSearchQuery {
            query: "unique_wave2_alpha_token".to_string(),
            mode: HybridSearchMode::KeywordOnly,
            keyword_weight: 1.0,
            vector_weight: 0.0,
            language_filter: Some("rust".to_string()),
            file_pattern: Some("*.rs".to_string()),
            limit: 5,
        };
        let kw_res = engine.search(&kw_q).await.expect("keyword search");
        assert!(kw_res.iter().all(|r| r.language == "rust"));

        // VectorOnly
        let vec_q = HybridSearchQuery {
            query: "unique_wave2_alpha_token".to_string(),
            mode: HybridSearchMode::VectorOnly,
            keyword_weight: 0.0,
            vector_weight: 1.0,
            language_filter: None,
            file_pattern: None,
            limit: 5,
        };
        let _vec_res = engine.search(&vec_q).await.expect("vector search");

        // Hybrid mode
        let hyb_q = HybridSearchQuery {
            query: "unique_wave2_alpha_token".to_string(),
            mode: HybridSearchMode::Hybrid,
            keyword_weight: 0.5,
            vector_weight: 0.5,
            language_filter: None,
            file_pattern: None,
            limit: 5,
        };
        // GH-2724: both searches find both functions, and each one is one result.
        let hyb_res = engine.search(&hyb_q).await.expect("hybrid search");
        let mut files: Vec<&str> = hyb_res.iter().map(|r| r.file_path.as_str()).collect();
        files.sort_unstable();
        assert!(files.len() == 2 && files[0].ends_with("alpha.rs"), "{files:?}");
        assert!(hyb_res.iter().all(|r| r.keyword_score > 0.0 && r.vector_score > 0.0));

        // The index has the absolute path here; `similar` finds the file by another spelling, too.
        let other = src_dir.join("../src/alpha.rs");
        let similar = engine.semantic_engine.find_similar(&other.to_string_lossy(), 5).await;
        assert_eq!(similar.expect("indexed").len(), 2);

        // Direct merge_results exercising both overlap and disjoint paths
        let line = |line_number| KeywordMatch {
            file_path: "./src/alpha.rs".to_string(),
            line_number,
            content: "alpha();".to_string(),
        };
        let around = Some(("src/alpha.rs".to_string(), "alpha".to_string(), 1, 3));
        let km = vec![(line(2), around.clone()), (line(3), around), (line(9), None)];
        let sr = vec![
            SearchResult {
                file_path: "src/alpha.rs".to_string(),
                chunk_name: "alpha".to_string(),
                chunk_type: "function".to_string(),
                language: "rust".to_string(),
                start_line: 1,
                end_line: 1,
                similarity_score: 0.9,
                snippet: "fn alpha() {}".to_string(),
            },
            SearchResult {
                file_path: "src/other.rs".to_string(),
                chunk_name: "other".to_string(),
                chunk_type: "function".to_string(),
                language: "rust".to_string(),
                start_line: 1,
                end_line: 3,
                similarity_score: 0.7,
                snippet: "fn other() {}".to_string(),
            },
        ];
        let merged = engine.merge_results(km, sr, (0.5, 0.5));
        let found: Vec<_> = merged.iter().map(|r| (r.file_path.as_str(), r.start_line)).collect();
        assert_eq!(found, [("src/alpha.rs", 1), ("src/other.rs", 1), ("./src/alpha.rs", 9)]);
        assert!((merged[0].hybrid_score - 1.0 / 61.0).abs() < 1e-9);
    }
}
