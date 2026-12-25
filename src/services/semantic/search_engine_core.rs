// SemanticSearchEngine implementation
// Extracted from search_engine.rs for modularity

/// The name the index uses for a language; an error for one whose files it never reads.
pub(crate) fn indexed_language(name: Option<&str>) -> Result<Option<String>, String> {
    let known = ["rust", "typescript", "python", "c", "cpp", "go"];
    let Some(name) = name else { return Ok(None) };
    let lower = name.to_ascii_lowercase();
    if known.contains(&lower.as_str()) {
        return Ok(Some(lower));
    }
    Err(format!("No {name} files are indexed. Known languages: {}", known.join(", ")))
}

impl SemanticSearchEngine {
    /// Create new search engine with local embeddings
    ///
    /// # Arguments
    /// * `db_path` - Path to vector database
    ///
    /// # Note
    /// This version uses pure Rust TF-IDF embeddings via aprender.
    /// No external API keys or internet connection required.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn new(db_path: &str) -> Result<Self, String> {
        let vector_db = TursoVectorDB::new_local(db_path).await?;
        let mut embedder = LocalEmbedder::new();
        embedder.words = RwLock::new(vector_db.words()?);

        Ok(Self {
            vector_db: Arc::new(vector_db),
            embedder: Arc::new(RwLock::new(embedder)),
        })
    }

    /// Persist the indexed embeddings to disk (#568). No-op for in-memory stores.
    pub async fn save(&self) -> Result<(), String> {
        self.vector_db.save().await
    }

    /// Number of indexed chunks currently in the store.
    pub async fn entry_count(&self) -> Result<usize, String> {
        Ok(self.vector_db.get_stats().await?.total_entries)
    }

    /// Search code by natural language query
    ///
    /// # Arguments
    /// * `query` - Search query
    ///
    /// # Returns
    /// Ranked search results
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn search(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, String> {
        if query.query.trim().is_empty() {
            return Err("Query cannot be empty".to_string());
        }

        match query.mode {
            SearchMode::SemanticOnly => self.semantic_search(query).await,
            SearchMode::KeywordOnly => self.keyword_search(query).await,
            SearchMode::Hybrid => self.hybrid_search(query).await,
        }
    }

    /// Semantic search using vector similarity with local TF-IDF embeddings
    async fn semantic_search(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, String> {
        // Generate embedding for query using local embedder
        let query_embedding = {
            let embedder = self
                .embedder
                .read()
                .map_err(|e| format!("Lock error: {e}"))?;
            embedder.embed(&query.query)?
        };

        // Search vector database
        let db_results = self
            .vector_db
            .similarity_search(&query_embedding, query.limit * 2)
            .await?;

        // Apply filters and convert to SearchResult
        let mut results: Vec<SearchResult> = db_results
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

                // Chunk type filter
                if let Some(ref chunk_type) = query.chunk_type_filter {
                    let chunk_type_str = match chunk_type {
                        ChunkType::Function => "function",
                        ChunkType::Class => "class",
                        ChunkType::Module => "module",
                        ChunkType::File => "file",
                        ChunkType::Struct => "struct",
                        ChunkType::Enum => "enum",
                        ChunkType::Trait => "trait",
                        ChunkType::TypeAlias => "type",
                        ChunkType::Impl => "impl",
                        ChunkType::TestModule => "test_module",
                    };
                    if r.chunk_type != chunk_type_str {
                        return false;
                    }
                }

                true
            })
            .map(|r| {
                let snippet = format!(
                    "{} {} ({}:{})",
                    r.chunk_type, r.chunk_name, r.start_line, r.end_line
                );

                SearchResult {
                    file_path: r.file_path,
                    chunk_name: r.chunk_name,
                    chunk_type: r.chunk_type,
                    language: r.language,
                    similarity_score: r.similarity,
                    snippet,
                    start_line: r.start_line,
                    end_line: r.end_line,
                }
            })
            .collect();

        results.truncate(query.limit);
        Ok(results)
    }

    /// Keyword-only search using simple text matching
    async fn keyword_search(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, String> {
        // For keyword search, we search all embeddings and filter by content match
        // This is a simple implementation - could be enhanced with proper full-text search
        let all_results = self
            .vector_db
            .similarity_search(&vec![0.0; 256], query.limit * 10)
            .await?;

        let keywords: Vec<&str> = query.query.split_whitespace().collect();

        let mut results: Vec<SearchResult> = all_results
            .into_iter()
            .filter(|r| {
                // Check if any keyword matches
                let searchable =
                    format!("{} {} {}", r.file_path, r.chunk_name, r.chunk_type).to_lowercase();
                keywords
                    .iter()
                    .any(|kw| searchable.contains(&kw.to_lowercase()))
            })
            .filter(|r| {
                if let Some(ref lang) = query.language_filter {
                    &r.language == lang
                } else {
                    true
                }
            })
            .map(|r| {
                let snippet = format!(
                    "{} {} ({}:{})",
                    r.chunk_type, r.chunk_name, r.start_line, r.end_line
                );

                SearchResult {
                    file_path: r.file_path,
                    chunk_name: r.chunk_name,
                    chunk_type: r.chunk_type,
                    language: r.language,
                    similarity_score: 1.0, // Keyword matches are binary
                    snippet,
                    start_line: r.start_line,
                    end_line: r.end_line,
                }
            })
            .collect();

        results.truncate(query.limit);
        Ok(results)
    }

    /// Hybrid search combining semantic and keyword matching
    async fn hybrid_search(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, String> {
        // Get results from both methods
        let semantic_results = self.semantic_search(query).await?;
        let keyword_results = self.keyword_search(query).await?;

        // Merge results using Reciprocal Rank Fusion (RRF)
        use std::collections::HashMap;
        let mut scores: HashMap<String, f64> = HashMap::new();
        let k = 60.0; // RRF constant

        for (rank, result) in semantic_results.iter().enumerate() {
            let key = format!("{}:{}", result.file_path, result.chunk_name);
            *scores.entry(key).or_default() += 1.0 / (k + rank as f64 + 1.0);
        }

        for (rank, result) in keyword_results.iter().enumerate() {
            let key = format!("{}:{}", result.file_path, result.chunk_name);
            *scores.entry(key).or_default() += 1.0 / (k + rank as f64 + 1.0);
        }

        // Combine and sort
        let mut all_results: Vec<SearchResult> = semantic_results
            .into_iter()
            .chain(keyword_results)
            .collect();

        // Deduplicate
        let mut seen = std::collections::HashSet::new();
        all_results.retain(|r| {
            let key = format!("{}:{}", r.file_path, r.chunk_name);
            seen.insert(key)
        });

        // Sort by RRF score
        all_results.sort_by(|a, b| {
            let key_a = format!("{}:{}", a.file_path, a.chunk_name);
            let key_b = format!("{}:{}", b.file_path, b.chunk_name);
            let score_a = scores.get(&key_a).unwrap_or(&0.0);
            let score_b = scores.get(&key_b).unwrap_or(&0.0);
            score_b
                .partial_cmp(score_a)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        all_results.truncate(query.limit);
        Ok(all_results)
    }

    /// The indexed chunks of a file. The index has the path as `embed sync` walked it, `./src/a.rs` or
    /// absolute; the user may write it in another way (GH-2724).
    async fn chunks_of_file(
        &self,
        path: &str,
    ) -> Result<Vec<super::turso_vector_db::SearchResult>, String> {
        let plain = path.trim_start_matches("./");
        let mut spellings = vec![path.to_string(), plain.to_string(), format!("./{plain}")];
        if let (Ok(full), Ok(here)) = (std::fs::canonicalize(path), std::env::current_dir()) {
            spellings.push(full.to_string_lossy().into_owned());
            if let Ok(inside) = full.strip_prefix(&here) {
                spellings.push(format!("./{}", inside.display()));
                spellings.push(inside.to_string_lossy().into_owned());
            }
        }
        for spelling in &spellings {
            let chunks = self.vector_db.query_by_file(spelling).await?;
            if !chunks.is_empty() {
                return Ok(chunks);
            }
        }
        Ok(Vec::new())
    }

    /// The smallest indexed chunk around a line, as (path in the index, name, first and last line).
    pub(crate) async fn chunk_at(
        &self,
        path: &str,
        line: usize,
    ) -> Result<Option<(String, String, usize, usize)>, String> {
        let chunks = self.chunks_of_file(path).await?.into_iter();
        let around = chunks.filter(|c| (c.start_line..=c.end_line).contains(&line));
        let smallest = around.min_by_key(|c| c.end_line - c.start_line);
        Ok(smallest.map(|c| (c.file_path, c.chunk_name, c.start_line, c.end_line)))
    }

    /// Find code similar to a reference file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn find_similar(
        &self,
        file_path: &str,
        limit: usize,
    ) -> Result<Vec<SearchResult>, String> {
        let file_embeddings = self.chunks_of_file(file_path).await?;

        if file_embeddings.is_empty() {
            return Err(format!("File not indexed: {file_path}"));
        }

        let reference_embedding = &file_embeddings[0].embedding;

        let results = self
            .vector_db
            .similarity_search(reference_embedding, limit)
            .await?;

        let search_results = results
            .into_iter()
            .map(|r| {
                let snippet = format!(
                    "{} {} ({}:{})",
                    r.chunk_type, r.chunk_name, r.start_line, r.end_line
                );

                SearchResult {
                    file_path: r.file_path,
                    chunk_name: r.chunk_name,
                    chunk_type: r.chunk_type,
                    language: r.language,
                    similarity_score: r.similarity,
                    snippet,
                    start_line: r.start_line,
                    end_line: r.end_line,
                }
            })
            .collect();

        Ok(search_results)
    }

    /// Index a directory using local TF-IDF embeddings
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn index_directory(&self, path: &Path) -> Result<IndexStats, String> {
        self.index_files(path, None).await
    }

    /// Index the files of one language (see [`indexed_language`]), or all of them.
    pub(crate) async fn index_files(
        &self,
        path: &Path,
        only: Option<&str>,
    ) -> Result<IndexStats, String> {
        let start = Instant::now();
        let mut stats = IndexStats {
            total_files: 0,
            total_chunks: 0,
            created: 0,
            updated: 0,
            skipped: 0,
            duration_ms: 0,
        };

        // First pass: collect all code chunks to build TF-IDF vocabulary
        let mut files: Vec<(String, Vec<super::chunker::CodeChunk>)> = Vec::new();
        let mut all_contents: Vec<String> = Vec::new();

        for entry in WalkDir::new(path)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let file_path = entry.path();

            let language = match Self::detect_language(file_path) {
                Some(lang) => lang,
                None => continue,
            };

            let content = match std::fs::read_to_string(file_path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            let chunks = match chunk_code(&content, language) {
                Ok(chunks) => chunks,
                Err(_) => continue,
            };

            // The statistics are those of all languages, also when only one of them is indexed now.
            all_contents.extend(chunks.iter().map(|chunk| chunk.content.clone()));
            if chunks.is_empty() || only.is_some_and(|only| only != language.as_str()) {
                continue;
            }

            stats.total_files += 1;
            stats.total_chunks += chunks.len();
            files.push((file_path.to_string_lossy().into_owned(), chunks));
        }

        // Fit the TF-IDF vectorizer on all collected content
        if !all_contents.is_empty() {
            let embedder = self
                .embedder
                .read()
                .map_err(|e| format!("Lock error: {e}"))?;
            embedder.fit(&all_contents)?;
            let words = embedder.words.read().map_err(|e| format!("Lock error: {e}"))?;
            self.vector_db.set_words(words.clone())?;
        }

        // Second pass: generate embeddings and store
        for (file_path, chunks) in files {
            // The index may know the file by another spelling: `./a.rs`, `a.rs` or the full path.
            let known = self.chunks_of_file(&file_path).await?;
            let file_path = known.first().map_or(file_path, |chunk| chunk.file_path.clone());
            let mut current: Vec<_> =
                chunks.iter().map(|c| (c.start_line, c.content_checksum.clone())).collect();
            current.sort();
            let indexed = self.vector_db.chunks_of(&file_path)?;
            if indexed == current {
                stats.skipped += chunks.len();
                continue;
            }
            // A changed function kept its old vector and lines, because its name was known already.
            self.vector_db.delete_by_file(&file_path).await?;
            let count = if indexed.is_empty() { &mut stats.created } else { &mut stats.updated };
            *count += chunks.len();
            for chunk in chunks {
                // Generate embedding using local TF-IDF
                let embedding = {
                    let embedder = self
                        .embedder
                        .read()
                        .map_err(|e| format!("Lock error: {e}"))?;
                    embedder.embed(&chunk.content)?
                };

                let entry = EmbeddingEntry {
                    file_path: file_path.clone(),
                    chunk_name: chunk.chunk_name,
                    chunk_type: format!("{:?}", chunk.chunk_type).to_lowercase(),
                    language: chunk.language,
                    start_line: chunk.start_line,
                    end_line: chunk.end_line,
                    content_checksum: chunk.content_checksum,
                    embedding,
                    model: "aprender-tfidf-local".to_string(),
                };

                self.vector_db.insert(&entry).await?;
            }
        }

        stats.duration_ms = start.elapsed().as_millis() as u64;

        Ok(stats)
    }

    /// Get total embedding count
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn embedding_count(&self) -> Result<usize, String> {
        // Get dimension without holding lock across await
        let dim = {
            let embedder = self
                .embedder
                .read()
                .map_err(|e| format!("Lock error: {e}"))?;
            embedder.dimension()
        };
        let all = self
            .vector_db
            .similarity_search(&vec![0.0; dim], usize::MAX)
            .await?;
        Ok(all.len())
    }

    /// Detect programming language from file extension
    fn detect_language(path: &Path) -> Option<Language> {
        let extension = path.extension()?.to_str()?;

        match extension {
            "rs" => Some(Language::Rust),
            "ts" | "tsx" => Some(Language::TypeScript),
            "py" => Some(Language::Python),
            "c" | "h" => Some(Language::C),
            "cpp" | "cc" | "cxx" | "hpp" | "cu" | "cuh" => Some(Language::Cpp),
            "go" => Some(Language::Go),
            _ => None,
        }
    }

    /// Check if path matches pattern
    fn matches_pattern(path: &str, pattern: &str) -> bool {
        if let Some(suffix) = pattern.strip_prefix('*') {
            path.ends_with(suffix)
        } else {
            path.contains(pattern)
        }
    }
}
