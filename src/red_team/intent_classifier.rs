// Intent Classifier: Distinguish hallucination fixes from planned iterations
//
// Specification: Section 2.1 - Multi-Signal Temporal Analysis
// Implements 5-signal classification with <5% false positive rate target

// Type definitions: CommitIntent, CommitInfo, TestChanges, IntentClassification,
// SignalResult, IntentClassifier
include!("intent_classifier_types.rs");

// Core implementation: new(), classify(), aggregate_signals(), Default
include!("intent_classifier_core.rs");

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    // Signal analysis tests: constructor, keyword, issue, churn, test_changes, temporal
    include!("intent_classifier_tests_signals.rs");
}
