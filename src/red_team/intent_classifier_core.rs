impl IntentClassifier {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            hallucination_keywords: vec![
                "fix".to_string(),
                "bug".to_string(),
                "broken".to_string(),
                "error".to_string(),
                "regress".to_string(),
                "fail".to_string(),
                "incorrect".to_string(),
                "wrong".to_string(),
            ],
            iteration_keywords: vec![
                "refactor".to_string(),
                "improve".to_string(),
                "enhance".to_string(),
                "optimize".to_string(),
                "cleanup".to_string(),
                "add".to_string(),
                "extend".to_string(),
            ],
            grace_period_hours: 48,
            code_overlap_threshold: 0.8,
        }
    }

}

impl Default for IntentClassifier {
    fn default() -> Self {
        Self::new()
    }
}
