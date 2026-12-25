//! Coverage tests for WASM modules with 0% coverage
//!
//! This module provides comprehensive unit tests to ensure complete coverage
//! of error handling, type conversions, and utility functions.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod error_coverage_tests {}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod memory_pool_coverage_tests {}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod security_coverage_tests {
    use crate::services::wasm::security::{
        SecurityCategory, SecurityIssue, SecurityValidation, WasmSecurityValidator,
    };
    use crate::services::wasm::types::Severity;

    #[test]
    fn test_security_validator_new() {
        let validator = WasmSecurityValidator::new();
        // Ensure it creates without panic
        let _ = validator;
    }

    #[test]
    fn test_security_validator_default() {
        let validator = WasmSecurityValidator;
        // Ensure it creates without panic
        let _ = validator;
    }

    #[test]
    fn test_validate_valid_wasm() {
        let validator = WasmSecurityValidator::new();
        let valid_wasm = b"\0asm\x01\x00\x00\x00extra_data_here";
        let result = validator.validate(valid_wasm).unwrap();
        assert!(result.passed);
        assert!(result.issues.is_empty());
    }

    #[test]
    fn test_validate_invalid_magic() {
        let validator = WasmSecurityValidator::new();
        let invalid_wasm = b"WASM\x01\x00\x00\x00";
        let result = validator.validate(invalid_wasm).unwrap();
        assert!(!result.passed);
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].severity, Severity::Critical);
        assert_eq!(result.issues[0].category, SecurityCategory::InvalidFormat);
    }

    #[test]
    fn test_validate_too_small() {
        let validator = WasmSecurityValidator::new();
        let tiny_wasm = b"\0as";
        let result = validator.validate(tiny_wasm).unwrap();
        assert!(!result.passed);
        assert!(result
            .issues
            .iter()
            .any(|i| i.severity == Severity::Critical));
    }

    #[test]
    fn test_validate_large_file() {
        const TEST_LIMIT: usize = 64 * 1024;
        assert_eq!(WasmSecurityValidator::MAX_SAFE_FILE_SIZE, 100 * 1024 * 1024);
        let validator = WasmSecurityValidator::new();
        let mut large_wasm = vec![0, b'a', b's', b'm', 1, 0, 0, 0];
        large_wasm.resize(TEST_LIMIT + 1, 0);
        let result = validator
            .validate_with_max_size(&large_wasm, TEST_LIMIT)
            .expect("validate oversized wasm");
        assert!(!result.passed);
        assert!(result.issues.iter().any(|i| {
            i.severity == Severity::High && i.category == SecurityCategory::ResourceExhaustion
        }));
    }

    #[test]
    fn test_validate_text_clean() {
        let validator = WasmSecurityValidator::new();
        let result = validator.validate_text("(module)").unwrap();
        assert!(result.passed);
        assert!(result.issues.is_empty());
    }

    /// `validate_ast` was deleted: it took `_ast` and returned `Ok(())`, so the
    /// `--security` flag that reached it could not report anything. The text
    /// rules replace it and must actually fire.
    #[test]
    fn test_validate_text_reports_raw_memory_access() {
        let validator = WasmSecurityValidator::new();
        let result = validator
            .validate_text("export function f(p: usize): void { store<i32>(p, 1); }")
            .unwrap();
        assert!(!result.passed);
        assert!(result
            .issues
            .iter()
            .any(|issue| issue.category == SecurityCategory::MemorySafety));
    }

    #[test]
    fn test_security_issue_creation() {
        let issue = SecurityIssue {
            severity: Severity::High,
            description: "Test issue".to_string(),
            category: SecurityCategory::MemorySafety,
        };
        assert_eq!(issue.severity, Severity::High);
        assert_eq!(issue.description, "Test issue");
        assert_eq!(issue.category, SecurityCategory::MemorySafety);
    }

    #[test]
    fn test_security_validation_creation() {
        let validation = SecurityValidation {
            passed: true,
            issues: vec![],
        };
        assert!(validation.passed);
        assert!(validation.issues.is_empty());
    }

    #[test]
    fn test_security_categories() {
        let categories = vec![
            SecurityCategory::InvalidFormat,
            SecurityCategory::MemorySafety,
            SecurityCategory::ResourceExhaustion,
            SecurityCategory::CodeInjection,
            SecurityCategory::Other,
        ];

        for cat in categories {
            // Ensure Debug trait works
            let _ = format!("{:?}", cat);
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod traits_coverage_tests {}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod types_coverage_tests {
    use crate::services::wasm::types::*;
    use std::collections::HashMap;

    #[test]
    fn test_wasm_metrics_default() {
        let metrics = WasmMetrics::default();
        assert_eq!(metrics.memory_sections, 0);
        assert_eq!(metrics.function_count, 0);
        assert_eq!(metrics.import_count, 0);
    }

    #[test]
    fn test_memory_op_stats() {
        let stats = MemoryOpStats {
            loads: 10,
            stores: 5,
            grows: 1,
            atomic_ops: 2,
            simd_ops: 3,
            bulk_ops: 4,
        };
        assert_eq!(stats.loads, 10);
        assert_eq!(stats.simd_ops, 3);
    }

    #[test]
    fn test_wasm_complexity() {
        let complexity = WasmComplexity {
            cyclomatic: 10,
            memory_pressure: 75.5,
            indirect_call_overhead: 1.5,
            estimated_gas: 1000.0,
            cognitive: 15,
            hot_path_score: 0.8,
            max_loop_depth: 3,
        };
        assert_eq!(complexity.cyclomatic, 10);
        assert_eq!(complexity.memory_pressure, 75.5);
    }

    #[test]
    fn test_severity_display() {
        assert_eq!(Severity::Low.to_string(), "Low");
        assert_eq!(Severity::Medium.to_string(), "Medium");
        assert_eq!(Severity::High.to_string(), "High");
        assert_eq!(Severity::Critical.to_string(), "Critical");
    }

    #[test]
    fn test_severity_ordering() {
        assert!(Severity::Low < Severity::Medium);
        assert!(Severity::Medium < Severity::High);
        assert!(Severity::High < Severity::Critical);
    }

    #[test]
    fn test_wasm_opcode_from_u8() {
        assert_eq!(WasmOpcode::from(0x00), WasmOpcode::Unreachable);
        assert_eq!(WasmOpcode::from(0x01), WasmOpcode::Nop);
        assert_eq!(WasmOpcode::from(0x10), WasmOpcode::Call);
        assert_eq!(WasmOpcode::from(0x28), WasmOpcode::I32Load);
        assert_eq!(WasmOpcode::from(0x40), WasmOpcode::MemoryGrow);
        assert_eq!(WasmOpcode::from(0xFF), WasmOpcode::Other(0xFF));
    }

    #[test]
    fn test_wasm_opcode_all_variants() {
        let opcodes = vec![
            WasmOpcode::Unreachable,
            WasmOpcode::Nop,
            WasmOpcode::Block,
            WasmOpcode::Loop,
            WasmOpcode::If,
            WasmOpcode::Else,
            WasmOpcode::End,
            WasmOpcode::Br,
            WasmOpcode::BrIf,
            WasmOpcode::BrTable,
            WasmOpcode::Return,
            WasmOpcode::Call,
            WasmOpcode::CallIndirect,
            WasmOpcode::I32Load,
            WasmOpcode::I64Load,
            WasmOpcode::F32Load,
            WasmOpcode::F64Load,
            WasmOpcode::I32Store,
            WasmOpcode::I64Store,
            WasmOpcode::F32Store,
            WasmOpcode::F64Store,
            WasmOpcode::MemorySize,
            WasmOpcode::MemoryGrow,
            WasmOpcode::I32Const,
            WasmOpcode::I64Const,
            WasmOpcode::F32Const,
            WasmOpcode::F64Const,
            WasmOpcode::LocalGet,
            WasmOpcode::LocalSet,
            WasmOpcode::LocalTee,
            WasmOpcode::GlobalGet,
            WasmOpcode::GlobalSet,
            WasmOpcode::Other(0x99),
        ];

        for opcode in opcodes {
            // Test PartialEq and Hash traits
            assert_eq!(opcode, opcode);
            let mut map = HashMap::new();
            map.insert(opcode, 1);
            assert_eq!(map.get(&opcode), Some(&1));
        }
    }

    #[test]
    fn test_wasm_metrics_with_histogram() {
        let mut metrics = WasmMetrics::default();
        metrics.instruction_histogram.insert(WasmOpcode::Call, 10);
        metrics.instruction_histogram.insert(WasmOpcode::I32Load, 5);

        assert_eq!(
            metrics.instruction_histogram.get(&WasmOpcode::Call),
            Some(&10)
        );
        assert_eq!(
            metrics.instruction_histogram.get(&WasmOpcode::I32Load),
            Some(&5)
        );
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod complexity_coverage_tests {
    use crate::models::unified_ast::{AstDag, AstKind, FunctionKind, Language, UnifiedAstNode};
    use crate::services::wasm::complexity::WasmComplexityAnalyzer;

    #[test]
    fn test_complexity_analyzer_default() {
        let analyzer = WasmComplexityAnalyzer::default();
        // Just ensure it creates without panic
        let _ = analyzer;
    }

    #[test]
    fn test_analyze_ast() {
        let analyzer = WasmComplexityAnalyzer::new();
        let ast = AstDag::new();
        let result = analyzer.analyze_ast(&ast);
        assert!(result.is_ok());
        let complexity = result.unwrap();
        assert_eq!(complexity.cyclomatic, 5);
        assert_eq!(complexity.cognitive, 5);
    }

    #[test]
    fn test_analyze_text_simple() {
        let analyzer = WasmComplexityAnalyzer::new();
        let content = "(module)";
        let result = analyzer.analyze_text(content);
        assert!(result.is_ok());
        let complexity = result.unwrap();
        assert_eq!(complexity.cyclomatic, 0);
        assert_eq!(complexity.max_loop_depth, 1);
    }

    #[test]
    fn test_analyze_text_with_functions() {
        let analyzer = WasmComplexityAnalyzer::new();
        let content = r#"
(module
  (func $add (param i32 i32) (result i32)
    local.get 0
    local.get 1
    i32.add)
  (func $mul (param i32 i32) (result i32)
    local.get 0
    local.get 1
    i32.mul)
)"#;
        let result = analyzer.analyze_text(content);
        assert!(result.is_ok());
        let complexity = result.unwrap();
        assert!(complexity.cyclomatic > 0);
        assert_eq!(complexity.cyclomatic, 5); // Actual calculated value
    }

    #[test]
    fn test_analyze_text_large() {
        let analyzer = WasmComplexityAnalyzer::new();
        let mut content = String::from("(module\n");
        for i in 0..100 {
            content.push_str(&format!("  (func $f{} (result i32) i32.const {})\n", i, i));
        }
        content.push(')');

        let result = analyzer.analyze_text(&content);
        assert!(result.is_ok());
        let complexity = result.unwrap();
        assert!(complexity.cyclomatic > 100);
        assert!(complexity.memory_pressure > 0.0);
    }
}
