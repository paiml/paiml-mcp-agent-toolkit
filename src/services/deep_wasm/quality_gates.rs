#![cfg_attr(coverage_nightly, coverage(off))]
//! WASM Quality Gates
//!
//! Defines and enforces WASM quality metrics per Toyota Way principles.

use crate::services::deep_wasm::{
    DeepWasmResult, IssueSeverity, QualityGateResults, QualityViolation, WasmModuleAnalysis,
};

/// WASM-specific quality issue types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmIssueType {
    UnreachableCode,
    UnboundedLoop,
    StackOverflow,
    MemoryLeak,
    UndefinedBehavior,
    TypeUnsafety,
}

/// WASM quality gates configuration
#[derive(Debug, Clone)]
pub struct WasmQualityGates {
    pub max_module_size: u64,
    pub max_wasm_complexity: u32,
    pub min_source_map_coverage: f64,
    pub max_stack_depth: u32,
    pub zero_tolerance: Vec<WasmIssueType>,
}

impl Default for WasmQualityGates {
    fn default() -> Self {
        Self {
            max_module_size: 10_485_760, // 10 MB
            max_wasm_complexity: 20,
            min_source_map_coverage: 0.95,
            max_stack_depth: 1000,
            zero_tolerance: vec![
                WasmIssueType::UnreachableCode,
                WasmIssueType::UnboundedLoop,
                WasmIssueType::StackOverflow,
                WasmIssueType::MemoryLeak,
                WasmIssueType::UndefinedBehavior,
                WasmIssueType::TypeUnsafety,
            ],
        }
    }
}

impl WasmQualityGates {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    fn evaluate_zero_tolerance(
        &self,
        analysis: &WasmModuleAnalysis,
        violations: &mut Vec<QualityViolation>,
    ) {
        if self
            .zero_tolerance
            .contains(&WasmIssueType::UnreachableCode)
            && analysis.has_unreachable
        {
            violations.push(QualityViolation {
                rule: "zero_tolerance:unreachable_code".to_string(),
                severity: IssueSeverity::Critical,
                message: "WASM module contains `unreachable` trap instruction".to_string(),
            });
        }
        if self.zero_tolerance.contains(&WasmIssueType::UnboundedLoop)
            && analysis.has_unbounded_loop
        {
            violations.push(QualityViolation {
                rule: "zero_tolerance:unbounded_loop".to_string(),
                severity: IssueSeverity::Critical,
                message: "WASM module contains syntactic unbounded loop (`br 0` with no exit)"
                    .to_string(),
            });
        }
        if self.zero_tolerance.contains(&WasmIssueType::StackOverflow)
            && analysis.max_stack_depth > self.max_stack_depth
        {
            violations.push(QualityViolation {
                rule: "zero_tolerance:stack_overflow".to_string(),
                severity: IssueSeverity::Critical,
                message: format!(
                    "Static operand stack depth {} exceeds max_stack_depth {}",
                    analysis.max_stack_depth, self.max_stack_depth
                ),
            });
        }
    }

    /// Evaluate all configured WASM quality gates (#2427).
    pub fn evaluate(&self, analysis: &WasmModuleAnalysis) -> DeepWasmResult<QualityGateResults> {
        let mut violations = Vec::new();

        if analysis.module_size_bytes > self.max_module_size {
            violations.push(QualityViolation {
                rule: "max_module_size".to_string(),
                severity: IssueSeverity::High,
                message: format!(
                    "Module size {} exceeds limit {}",
                    analysis.module_size_bytes, self.max_module_size
                ),
            });
        }

        if analysis.max_complexity > self.max_wasm_complexity {
            violations.push(QualityViolation {
                rule: "max_wasm_complexity".to_string(),
                severity: IssueSeverity::Medium,
                message: format!(
                    "Max complexity {} exceeds limit {}",
                    analysis.max_complexity, self.max_wasm_complexity
                ),
            });
        }

        if analysis.max_stack_depth > self.max_stack_depth
            && !self.zero_tolerance.contains(&WasmIssueType::StackOverflow)
        {
            violations.push(QualityViolation {
                rule: "max_stack_depth".to_string(),
                severity: IssueSeverity::High,
                message: format!(
                    "Max stack depth {} exceeds limit {}",
                    analysis.max_stack_depth, self.max_stack_depth
                ),
            });
        }

        if self.min_source_map_coverage > 0.0 && !analysis.has_source_map {
            violations.push(QualityViolation {
                rule: "min_source_map_coverage".to_string(),
                severity: IssueSeverity::Low,
                message: "Source map is missing".to_string(),
            });
        }

        self.evaluate_zero_tolerance(analysis, &mut violations);

        Ok(QualityGateResults {
            passed: violations.is_empty(),
            violations,
        })
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::deep_wasm::WasmInspector;

    #[test]
    fn test_quality_gates_creation() {
        let gates = WasmQualityGates::new();
        assert_eq!(gates.max_module_size, 10_485_760);
    }

    #[test]
    fn test_quality_gates_default() {
        let gates = WasmQualityGates::default();
        assert_eq!(gates.zero_tolerance.len(), 6);
    }

    #[test]
    fn test_evaluate_passing_module() {
        let gates = WasmQualityGates::new();
        let analysis = WasmModuleAnalysis {
            module_size_bytes: 1000,
            function_count: 10,
            exported_functions: 5,
            max_complexity: 10,
            has_dwarf: false,
            has_source_map: true,
            ..Default::default()
        };

        let result = gates.evaluate(&analysis).expect("evaluate");
        assert!(result.passed);
        assert!(result.violations.is_empty());
    }

    #[test]
    fn test_evaluate_fails_on_real_wasm_with_unreachable_and_stack_depth() {
        // Real WASM binary: () -> () containing i32.const 1, i32.const 2, drop, drop, unreachable
        let wasm_with_unreachable: &[u8] = &[
            0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
            0x03, 0x02, 0x01, 0x00, 0x0a, 0x0b, 0x01, 0x09, 0x00, 0x41, 0x01, 0x41, 0x02, 0x1a,
            0x1a, 0x00, 0x0b,
        ];
        let inspector = WasmInspector::new();
        let mut analysis = inspector
            .inspect_bytes(wasm_with_unreachable)
            .expect("inspect_bytes");
        analysis.has_source_map = true;
        assert!(analysis.has_unreachable);
        assert_eq!(analysis.max_stack_depth, 2);

        let mut gates = WasmQualityGates::new();
        gates.max_stack_depth = 1;
        let result = gates.evaluate(&analysis).expect("evaluate");
        assert!(!result.passed);
        assert!(result
            .violations
            .iter()
            .any(|v| v.rule == "zero_tolerance:unreachable_code"));
        assert!(result
            .violations
            .iter()
            .any(|v| v.rule == "zero_tolerance:stack_overflow"));
    }
}
