// Winnowing algorithm implementation for code fingerprinting.
// Provides k-gram extraction, fingerprint selection via sliding window,
// Jaccard similarity between fingerprint sets, and substring match detection.

impl Winnowing {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new(window_size: usize, k_gram_size: usize) -> Self {
        Self {
            window_size,
            k_gram_size,
        }
    }

}
