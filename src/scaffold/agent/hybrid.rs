#![cfg_attr(coverage_nightly, coverage(off))]
//! Hybrid agent architecture specifications.

use serde::{Deserialize, Serialize};

/// Specification for the deterministic core.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreSpec {
    /// Method used to verify correctness.
    pub verification_method: VerificationMethod,
    /// Maximum allowed complexity.
    pub max_complexity: u32,
    /// Invariants that must hold.
    pub invariants: Vec<Invariant>,
}

impl CoreSpec {
    /// Create a new core specification.
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {
            verification_method: VerificationMethod::PropertyTests,
            max_complexity: 10,
            invariants: Vec::new(),
        }
    }
}

impl Default for CoreSpec {
    fn default() -> Self {
        Self::new()
    }
}

/// Specification for the probabilistic wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WrapperSpec {
    /// Model type to use.
    pub model_type: ModelType,
    /// Fallback strategy when model fails.
    pub fallback_strategy: FallbackStrategy,
    /// Confidence threshold for accepting results.
    pub confidence_threshold: f64,
}

impl WrapperSpec {
    /// Create a new wrapper specification.
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {
            model_type: ModelType::GPT4,
            fallback_strategy: FallbackStrategy::Deterministic,
            confidence_threshold: 0.95,
        }
    }
}

impl Default for WrapperSpec {
    fn default() -> Self {
        Self::new()
    }
}

/// Methods for verifying correctness.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum VerificationMethod {
    /// Property-based testing.
    PropertyTests,
    /// Formal proof.
    FormalProof,
    /// Model checking.
    ModelChecking,
}

/// Types of models for the probabilistic wrapper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ModelType {
    /// `OpenAI` GPT-4.
    GPT4,
    /// Anthropic Claude.
    Claude,
    /// Local model with specified path.
    Local(String),
}

/// Fallback strategies when the model fails.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FallbackStrategy {
    /// Fall back to deterministic implementation.
    Deterministic,
    /// Return a default value.
    DefaultValue,
    /// Return an error.
    Error,
}

/// An invariant that must hold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invariant {
    /// Name of the invariant.
    pub name: String,
    /// Description of what the invariant checks.
    pub description: String,
    /// Severity if the invariant is violated.
    pub severity: InvariantSeverity,
}

/// Severity levels for invariant violations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InvariantSeverity {
    /// Warning level - logged but not fatal.
    Warning,
    /// Error level - causes failure.
    Error,
    /// Critical level - immediate panic.
    Critical,
}

/// Only tests need these.
#[cfg(test)]
impl CoreSpec {
    /// Set the verification method.
    pub fn verification_method(mut self, method: VerificationMethod) -> Self {
        self.verification_method = method;
        self
    }
}

/// Only tests need these.
#[cfg(test)]
impl Invariant {
    /// Create a new invariant.
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            severity: InvariantSeverity::Error,
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_core_spec_builder() {
        let mut spec = CoreSpec::new()
            .verification_method(VerificationMethod::FormalProof)
            .max_complexity(5);
        spec.invariants
            .push(Invariant::new("test", "Test invariant"));

        assert!(matches!(
            spec.verification_method,
            VerificationMethod::FormalProof
        ));
        assert_eq!(spec.max_complexity, 5);
        assert_eq!(spec.invariants.len(), 1);
    }

    // --- PMAT-636 additions: cover untested surface area ---

    #[test]
    fn test_core_spec_new_initial_state() {
        let spec = CoreSpec::new();
        assert!(matches!(
            spec.verification_method,
            VerificationMethod::PropertyTests
        ));
        assert_eq!(spec.max_complexity, 10);
        assert!(spec.invariants.is_empty());
    }

    #[test]
    fn test_core_spec_default_delegates_to_new() {
        let a = CoreSpec::default();
        let b = CoreSpec::new();
        assert_eq!(a.max_complexity, b.max_complexity);
        assert_eq!(a.invariants.len(), b.invariants.len());
        assert!(matches!(
            a.verification_method,
            VerificationMethod::PropertyTests
        ));
    }

    #[test]
    fn test_wrapper_spec_new_initial_state() {
        let spec = WrapperSpec::new();
        assert_eq!(spec.model_type, ModelType::GPT4);
        assert_eq!(spec.fallback_strategy, FallbackStrategy::Deterministic);
        assert_eq!(spec.confidence_threshold, 0.95);
    }

    #[test]
    fn test_wrapper_spec_default_delegates_to_new() {
        let a = WrapperSpec::default();
        let b = WrapperSpec::new();
        assert_eq!(a.model_type, b.model_type);
        assert_eq!(a.fallback_strategy, b.fallback_strategy);
        assert_eq!(a.confidence_threshold, b.confidence_threshold);
    }
}

/// Only tests need these.
#[cfg(test)]
impl CoreSpec {
    /// Set the highest allowed complexity.
    pub fn max_complexity(mut self, complexity: u32) -> Self {
        self.max_complexity = complexity;
        self
    }
}
