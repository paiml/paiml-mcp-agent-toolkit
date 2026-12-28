// RRF scoring methods — fuse(), calculate_improvement(), mean_reciprocal_rank()
// Included from rrf_fusion.rs — shares parent module scope (no `use` imports here)

impl RrfFusion {
    /// Create a new RRF fusion instance with default k=60
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self { k: 60.0 }
    }

    /// Fuse multiple ranked lists using RRF
    ///
    /// # Arguments
    /// * `lists` - Vec of (source_name, ranked_documents)
    /// * `limit` - Maximum number of results to return
    ///
    /// # Returns
    /// Fused results sorted by RRF score
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn fuse(&self, lists: Vec<(&str, Vec<RankedDocument>)>, limit: usize) -> Vec<FusedResult> {
        let mut scores: HashMap<String, FusedResultBuilder> = HashMap::new();

        // Process each ranked list
        for (source, docs) in lists {
            for (rank, doc) in docs.into_iter().enumerate() {
                let rrf_contribution = 1.0 / (self.k + (rank as f32) + 1.0);

                let entry = scores
                    .entry(doc.id.clone())
                    .or_insert_with(|| FusedResultBuilder {
                        id: doc.id.clone(),
                        total_rrf: 0.0,
                        source_scores: HashMap::new(),
                        best_metadata: doc.metadata.clone(),
                        best_score: 0.0,
                        primary_source: source.to_string(),
                    });

                entry.total_rrf += rrf_contribution;
                entry
                    .source_scores
                    .insert(source.to_string(), doc.original_score);

                // Track best source for metadata
                if doc.original_score > entry.best_score {
                    entry.best_score = doc.original_score;
                    entry.best_metadata = doc.metadata;
                    entry.primary_source = source.to_string();
                }
            }
        }

        // Convert to results and sort by RRF score
        let mut results: Vec<FusedResult> = scores
            .into_values()
            .map(|b| FusedResult {
                id: b.id,
                rrf_score: b.total_rrf,
                source_scores: b.source_scores,
                metadata: b.best_metadata,
                primary_source: b.primary_source,
            })
            .collect();

        results.sort_by(|a, b| {
            b.rrf_score
                .partial_cmp(&a.rrf_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        results.truncate(limit);
        results
    }

}
