//! Integration tests for WASM modules to ensure proper coverage tracking
//!
//! These tests use the public API to ensure LLVM coverage properly tracks execution.

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {

    #[test]
    fn test_security_integration() {
        use crate::services::wasm::security::*;
        use crate::services::wasm::types::Severity;

        // Test validator creation
        let validator = WasmSecurityValidator::new();

        // Test valid WASM
        let valid_wasm = b"\0asm\x01\x00\x00\x00\x10\x00\x00\x00extra_data";
        let result = validator.validate(valid_wasm).unwrap();
        assert!(result.passed);
        assert!(result.issues.is_empty());

        // Test invalid magic number
        let invalid_wasm = b"WASM\x01\x00\x00\x00";
        let result = validator.validate(invalid_wasm).unwrap();
        assert!(!result.passed);
        assert!(!result.issues.is_empty());
        assert_eq!(result.issues[0].severity, Severity::Critical);
        assert_eq!(result.issues[0].category, SecurityCategory::InvalidFormat);

        // Test too small file
        let tiny_wasm = b"\0a";
        let result = validator.validate(tiny_wasm).unwrap();
        assert!(!result.passed);

        // Test large file (default cap is 100 MiB; test boundary with a 64 KiB cap)
        const TEST_LIMIT: usize = 64 * 1024;
        assert_eq!(WasmSecurityValidator::MAX_SAFE_FILE_SIZE, 100 * 1024 * 1024);
        let mut large_wasm = vec![0, b'a', b's', b'm', 1, 0, 0, 0];
        large_wasm.resize(TEST_LIMIT + 1, 0);
        let result = validator
            .validate_with_max_size(&large_wasm, TEST_LIMIT)
            .expect("validate oversized wasm");
        assert!(!result.passed);
        assert!(result.issues.iter().any(|i| {
            i.severity == Severity::High && i.category == SecurityCategory::ResourceExhaustion
        }));

        // Text validation: `validate_ast` is gone — it was `Ok(())` for every
        // input and its callers only ever handed it the empty `AstDag` the WAT
        // and AssemblyScript parsers return.
        let result = validator.validate_text("(module)").unwrap();
        assert!(result.passed);

        let result = validator.validate_text("(module (memory 1))").unwrap();
        assert!(
            !result.passed,
            "memory with no maximum is an unbounded-growth finding"
        );

        // Test SecurityIssue
        let issue = SecurityIssue {
            severity: Severity::Medium,
            description: "Test security issue".to_string(),
            category: SecurityCategory::MemorySafety,
        };
        assert_eq!(issue.severity, Severity::Medium);
        assert_eq!(issue.description, "Test security issue");

        // Test all SecurityCategory variants
        let categories = vec![
            SecurityCategory::InvalidFormat,
            SecurityCategory::MemorySafety,
            SecurityCategory::ResourceExhaustion,
            SecurityCategory::CodeInjection,
            SecurityCategory::Other,
        ];
        for cat in categories {
            let _ = format!("{:?}", cat);
        }
    }

    #[test]
    fn test_types_integration() {
        use crate::services::wasm::types::*;

        // Test WebAssemblyVariant
        // Test WasmMetrics
        let mut metrics = WasmMetrics {
            function_count: 10,
            import_count: 5,
            ..Default::default()
        };
        metrics.instruction_histogram.insert(WasmOpcode::Call, 20);
        assert_eq!(metrics.function_count, 10);
        assert_eq!(
            *metrics
                .instruction_histogram
                .get(&WasmOpcode::Call)
                .unwrap(),
            20
        );

        // Test MemoryOpStats
        let stats = MemoryOpStats {
            loads: 100,
            stores: 50,
            grows: 2,
            atomic_ops: 10,
            simd_ops: 5,
            bulk_ops: 3,
        };
        assert_eq!(stats.loads, 100);
        assert_eq!(stats.stores, 50);

        // Test WasmComplexity
        // Test Severity
        assert_eq!(Severity::Low.to_string(), "Low");
        assert_eq!(Severity::Medium.to_string(), "Medium");
        assert_eq!(Severity::High.to_string(), "High");
        assert_eq!(Severity::Critical.to_string(), "Critical");
        assert!(Severity::Low < Severity::Critical);

        // Test WasmOpcode conversions
        assert_eq!(WasmOpcode::from(0x00), WasmOpcode::Unreachable);
        assert_eq!(WasmOpcode::from(0x10), WasmOpcode::Call);
        assert_eq!(WasmOpcode::from(0x28), WasmOpcode::I32Load);
        assert_eq!(WasmOpcode::from(0xFF), WasmOpcode::Other(0xFF));
    }
}
