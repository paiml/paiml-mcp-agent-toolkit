

/// Intent classifier.
pub struct IntentClassifier {
    hallucination_keywords: Vec<String>,
    iteration_keywords: Vec<String>,
    grace_period_hours: i64,
    code_overlap_threshold: f64,
}
