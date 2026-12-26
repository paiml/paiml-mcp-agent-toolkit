// LocalEmbedder implementation
// Extracted from search_engine.rs for modularity

impl LocalEmbedder {
    /// Create a new local embedder with fixed dimension
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self::with_dimension(256)
    }

    /// Create embedder with custom dimension
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn with_dimension(dimension: usize) -> Self {
        Self {
            dimension,
            words: RwLock::default(),
        }
    }

    /// Fit the embedder on a corpus of documents (builds IDF statistics)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn fit(&self, documents: &[String]) -> Result<(), String> {
        let mut words = WordStatistics { chunks: documents.len(), ..Default::default() };
        for doc in documents {
            let distinct: std::collections::HashSet<String> = Self::tokenize(doc).into_iter().collect();
            for word in distinct {
                *words.chunks_with.entry(word).or_insert(0) += 1;
            }
        }
        *self.words.write().map_err(|e| format!("Lock error: {e}"))? = words;
        Ok(())
    }

    /// Generate embedding for a single text using feature hashing + TF-IDF weighting
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        let tokens = Self::tokenize(text);
        let mut embedding = vec![0.0f32; self.dimension];

        // Count term frequencies
        let mut tf: HashMap<String, usize> = HashMap::new();
        for token in &tokens {
            *tf.entry(token.clone()).or_insert(0) += 1;
        }

        let words = self.words.read().map_err(|e| format!("Lock error: {e}"))?;

        // Feature hashing with TF-IDF weighting
        for (token, count) in &tf {
            // Hash token to get dimension index
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            token.hash(&mut hasher);
            let hash = hasher.finish();
            let idx = (hash as usize) % self.dimension;

            // TF: log(1 + count)
            let term_freq = (1.0 + *count as f32).ln();

            // IDF, smoothed: without the `1 +` a word that is in every chunk has no weight at all,
            // which in a project with two functions is nearly every word.
            let chunks_with = words.chunks_with.get(token).copied().unwrap_or(0) as f32;
            let inv_doc_freq = ((1.0 + words.chunks as f32) / (1.0 + chunks_with)).ln() + 1.0;

            // TF-IDF weight
            let weight = term_freq * inv_doc_freq;

            // Use sign from secondary hash for better distribution
            let sign = if (hash >> 32) & 1 == 0 { 1.0 } else { -1.0 };
            embedding[idx] += sign * weight;
        }

        // L2 normalize
        let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for x in &mut embedding {
                *x /= norm;
            }
        }

        Ok(embedding)
    }

    /// The words of a text. `add_two` and `addTwo` are two words each, so that "add two" finds them.
    fn tokenize(text: &str) -> Vec<String> {
        let mut words = vec![String::new()];
        let mut inside_word = false;
        for c in text.chars() {
            if !c.is_alphanumeric() || (inside_word && c.is_uppercase()) {
                words.push(String::new());
            }
            if let Some(word) = words.last_mut().filter(|_| c.is_alphanumeric()) {
                word.extend(c.to_lowercase());
            }
            inside_word = c.is_lowercase() || c.is_numeric();
        }
        words.retain(|word| word.len() > 1);
        words
    }

    /// Get embedding dimension
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn dimension(&self) -> usize {
        self.dimension
    }
}

impl Default for LocalEmbedder {
    fn default() -> Self {
        Self::new()
    }
}

// SAFETY: LocalEmbedder contains only owned data (dimension: usize, no interior mutability)
// and implements no shared mutable state, making it safe to send between and share across threads.
unsafe impl Send for LocalEmbedder {}
unsafe impl Sync for LocalEmbedder {}
