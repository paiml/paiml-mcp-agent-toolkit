/// Minimum un-normalised TF score for a document to count as a match.
///
/// A document that shares only generic tokens (`fn`, `input`, ...) with the
/// query scores far below this, so it is dropped instead of being normalised
/// up to a top hit of 1.0.
///
/// Calibrated on the SQLite-load fixture: generic-only overlap scored 0.139 and
/// real near-duplicates 0.256 and 0.265, so 0.2 sits between them.
pub(crate) const MIN_TF_RELEVANCE: f32 = 0.2;

/// Un-normalised TF scores: `(doc_idx, term_score / query_terms)` for every
/// document that matches at least one query term.
fn tf_raw_scores(corpus: &[String], corpus_lower: &[String], query: &str) -> Vec<(usize, f32)> {
    let query_terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect();

    if query_terms.is_empty() {
        return Vec::new();
    }

    let mut results = Vec::new();
    for (doc_idx, doc_lower) in corpus_lower.iter().enumerate() {
        let mut term_score = 0.0f32;
        let mut term_count = 0;
        let doc_len_factor = 1.0 + (corpus[doc_idx].len() as f32).ln();

        for term in &query_terms {
            let count = doc_lower.matches(term.as_str()).count() as f32;
            if count > 0.0 {
                let tf = (1.0 + count.ln()) / doc_len_factor;
                term_score += tf;
                term_count += 1;
            }
        }

        if term_count > 0 {
            let score = term_score / query_terms.len() as f32;
            if score > 0.0 {
                results.push((doc_idx, score));
            }
        }
    }
    results
}

/// Scale scores so the best document is 1.0.
fn normalise_to_best(mut results: Vec<(usize, f32)>) -> Vec<(usize, f32)> {
    let max_score = results.iter().map(|(_, s)| *s).fold(0.0f32, f32::max);
    if max_score > 0.0 {
        for (_, score) in &mut results {
            *score /= max_score;
        }
    }
    results
}

/// TF scoring over an explicit corpus, normalised to the best document.
///
/// Free function so a caller can score documents it holds without a
/// `corpus` on the index (the state after a SQLite load).
pub(crate) fn tf_relevance_scores(
    corpus: &[String],
    corpus_lower: &[String],
    query: &str,
) -> Vec<(usize, f32)> {
    normalise_to_best(tf_raw_scores(corpus, corpus_lower, query))
}

/// Like [`tf_relevance_scores`], but drops documents whose raw score is below
/// [`MIN_TF_RELEVANCE`] before normalising, so weak overlap never becomes a top hit.
pub(crate) fn tf_relevance_scores_with_cutoff(
    corpus: &[String],
    corpus_lower: &[String],
    query: &str,
) -> Vec<(usize, f32)> {
    let mut raw = tf_raw_scores(corpus, corpus_lower, query);
    raw.retain(|(_, s)| *s >= MIN_TF_RELEVANCE);
    normalise_to_best(raw)
}

impl AgentContextIndex {
    /// Calculate relevance scores for all documents.
    ///
    /// Uses FTS5 BM25 when SQLite index is available (O(1) per-term lookup),
    /// falls back to TF-only O(n) scan otherwise.
    ///
    /// Returns (index, score) pairs for all documents with non-zero scores.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "score_range")]
    pub(crate) fn calculate_relevance_scores(
        &self,
        query: &str,
    ) -> Result<Vec<(usize, f32)>, String> {
        if let Some(ref db_path) = self.db_path {
            // FTS5 rowids are positions in the list the database was written from.
            // When the in-memory list is not that list (an unsaved drop, an unsaved
            // rebuild), those positions name other functions, so score this list.
            if !self.persisted_rows_match(db_path) {
                return self.calculate_relevance_scores_rebuilt(query);
            }
            // Try FTS5 BM25 search first (fast path)
            if let Ok(results) = self.calculate_relevance_scores_fts5(db_path, query) {
                if !results.is_empty() {
                    return Ok(results);
                }
            }
            // Fall through to TF scan if FTS5 fails or returns empty
        }

        self.calculate_relevance_scores_tf(query)
    }

    /// TF scoring over documents built from the in-memory list, for a list whose
    /// persisted rows do not match it. Positions come from this list only.
    fn calculate_relevance_scores_rebuilt(&self, query: &str) -> Result<Vec<(usize, f32)>, String> {
        use crate::services::agent_context::function_index::helpers::build_corpus_entry;

        let docs: Vec<String> = self.functions.iter().map(build_corpus_entry).collect();
        let docs_lower: Vec<String> = docs.iter().map(|d| d.to_lowercase()).collect();
        Ok(tf_relevance_scores(&docs, &docs_lower, query))
    }

    /// BM25 scoring via FTS5 inverted index (Robertson & Zaragoza, 2009).
    ///
    /// O(1) per-term lookup with built-in IDF weighting, Porter stemming,
    /// and stop word filtering. Returns every hit: the caller filters (path,
    /// grade, test, complexity) after this step, so a cap taken here would drop
    /// matches those filters keep (GH-2230).
    fn calculate_relevance_scores_fts5(
        &self,
        db_path: &std::path::Path,
        query: &str,
    ) -> Result<Vec<(usize, f32)>, String> {
        use crate::services::agent_context::function_index::sqlite_backend::{
            fts5_search, open_db_readonly,
        };
        let conn = open_db_readonly(db_path)?;
        // One row per indexed function bounds the hit count, so this limit never truncates.
        fts5_search(&conn, query, self.functions.len())
    }

    /// Legacy TF-only scoring via O(n) corpus scan.
    ///
    /// Used as fallback when no SQLite FTS5 index is available.
    fn calculate_relevance_scores_tf(&self, query: &str) -> Result<Vec<(usize, f32)>, String> {
        if self.corpus.is_empty() {
            return Ok(Vec::new());
        }
        Ok(tf_relevance_scores(&self.corpus, &self.corpus_lower, query))
    }

    /// Calculate relevance scores for a scoped subset of documents.
    ///
    /// Only scores the candidate indices instead of the full 42K corpus.
    #[allow(clippy::cast_possible_truncation)]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "score_range")]
    pub(crate) fn calculate_relevance_scores_scoped(
        &self,
        query: &str,
        candidates: &[usize],
    ) -> Result<Vec<(usize, f32)>, String> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let query_terms: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect();

        if query_terms.is_empty() {
            // No remaining query terms: return all candidates with equal score
            return Ok(candidates.iter().map(|&idx| (idx, 1.0)).collect());
        }

        let mut results = Vec::new();
        let mut max_score = 0.0f32;

        for &doc_idx in candidates {
            if doc_idx >= self.corpus_lower.len() {
                continue;
            }
            let doc_lower = &self.corpus_lower[doc_idx];
            let mut term_score = 0.0f32;
            let mut term_count = 0;
            let doc_len_factor = 1.0 + (self.corpus[doc_idx].len() as f32).ln();

            for term in &query_terms {
                let count = doc_lower.matches(term.as_str()).count() as f32;
                if count > 0.0 {
                    let tf = (1.0 + count.ln()) / doc_len_factor;
                    term_score += tf;
                    term_count += 1;
                }
            }

            if term_count > 0 {
                let score = term_score / query_terms.len() as f32;
                if score > 0.0 {
                    max_score = max_score.max(score);
                    results.push((doc_idx, score));
                }
            }
        }

        // Normalize
        if max_score > 0.0 {
            for (_, score) in &mut results {
                *score /= max_score;
            }
        }

        Ok(results)
    }

    /// Check if function passes filter options
    fn passes_filters(&self, idx: usize, options: &QueryOptions) -> bool {
        let Some(func) = self.functions.get(idx) else {
            return false;
        };

        // Exclude test files and test functions before applying `limit`
        if options.exclude_tests && is_test_function(func) {
            return false;
        }

        // Grade filter. Goes through crate::tdg::Grade (all eleven grades), not
        // a local five-letter table: `A-`/`B+`/`C-` used to match nothing and
        // therefore pass every threshold.
        if let Some(min_grade) = &options.min_grade {
            if !super::grades::grade_meets_threshold(&func.quality.tdg_grade, min_grade) {
                return false;
            }
        }

        // Complexity filter
        if let Some(max_complexity) = options.max_complexity {
            if func.quality.complexity > max_complexity {
                return false;
            }
        }

        // LOC filter
        if let Some(max_loc) = options.max_loc {
            if func.quality.loc > max_loc {
                return false;
            }
        }

        // Language filter
        if let Some(lang) = &options.language {
            if !func.language.eq_ignore_ascii_case(lang) {
                return false;
            }
        }

        // Path pattern filter.
        //
        // The MCP schema calls this a "Path glob pattern filter", but the check
        // was `file_path.contains(pattern)`: every glob metacharacter matched
        // nothing, so `**/tdg/**` silently returned an empty set where the bare
        // substring `src/tdg` returned five hits. `glob_matches` treats a
        // pattern without `*` as a substring, so plain prefixes keep working.
        if let Some(pattern) = &options.path_pattern {
            if !glob_matches(pattern, &func.file_path) {
                return false;
            }
        }

        // Exclude content patterns (like grep -v, repeatable)
        for exclude in &options.exclude_pattern {
            let exclude_lower = exclude.to_lowercase();
            let haystack =
                format!("{} {} {}", func.function_name, func.signature, func.source).to_lowercase();
            if haystack.contains(&exclude_lower) {
                return false;
            }
        }

        // Exclude file patterns (like rg --glob '!pattern', repeatable)
        for exclude_file in &options.exclude_file_pattern {
            if func.file_path.contains(exclude_file) || glob_matches(exclude_file, &func.file_path)
            {
                return false;
            }
        }

        true
    }
}

#[cfg(test)]
mod passes_filters_stale_index_tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn passes_filters_stale_index_does_not_panic() {
        // An index past `functions.len()` (stale after a rebuild) is filtered
        // out, not indexed.
        let index = AgentContextIndex {
            functions: vec![],
            name_index: HashMap::new(),
            file_index: HashMap::new(),
            corpus: vec![],
            corpus_lower: vec![],
            name_frequency: HashMap::new(),
            calls: HashMap::new(),
            called_by: HashMap::new(),
            graph_metrics: vec![],
            project_root: std::path::PathBuf::from("/test"),
            manifest: crate::services::agent_context::IndexManifest {
                version: "1.4.0".to_string(),
                built_at: "2025-01-01T00:00:00Z".to_string(),
                project_root: "/test".to_string(),
                function_count: 0,
                file_count: 0,
                languages: vec![],
                avg_tdg_score: 0.0,
                tdg_scale: crate::services::agent_context::TDG_SCALE.to_string(),
                file_checksums: HashMap::new(),
                last_incremental_changes: 0,
                run_counter: 0,
                built_at_commit: None,
            },
            db_path: None,
            coverage_off_files: HashSet::new(),
        };
        assert!(!index.passes_filters(3, &QueryOptions::default()));
    }
}
