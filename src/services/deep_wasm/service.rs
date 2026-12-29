#![cfg_attr(coverage_nightly, coverage(off))]
//! Deep WASM Service
//!
//! Main service that coordinates all deep WASM inspection components.

use crate::services::deep_wasm::{
    BytecodeAnalyzer, CorrelationEngine, DeepWasmAnalysisRequest, DeepWasmReport, DeepWasmResult,
    DisassembledFunction, Disassembler, DwarfParser, FunctionAnalysis, InstructionPattern,
    ModuleBytecodeAnalysis, PipelineOverview, SourceLanguage, SourceMapHandler, SourceMetrics,
    WasmInspector, WasmModuleAnalysis, WasmQualityGates,
};
use crate::services::rust_wasm_analyzer;
use std::fs;
use std::path::Path;
use wasmparser;

/// Deep WASM analysis service
pub struct DeepWasmService {
    wasm_inspector: WasmInspector,
    dwarf_parser: DwarfParser,
    source_map_handler: SourceMapHandler,
    correlation_engine: CorrelationEngine,
    quality_gates: WasmQualityGates,
    bytecode_analyzer: BytecodeAnalyzer,
    disassembler: Disassembler,
    enable_deep_analysis: bool,
}

impl DeepWasmService {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            wasm_inspector: WasmInspector::new(),
            dwarf_parser: DwarfParser::new(),
            source_map_handler: SourceMapHandler::new(),
            correlation_engine: CorrelationEngine::new(),
            quality_gates: WasmQualityGates::new(),
            bytecode_analyzer: BytecodeAnalyzer::new(),
            disassembler: Disassembler::new(),
            enable_deep_analysis: true,
        }
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// With quality gates.
    pub fn with_quality_gates(mut self, gates: WasmQualityGates) -> Self {
        self.quality_gates = gates;
        self
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn analyze(
        &self,
        request: DeepWasmAnalysisRequest,
    ) -> DeepWasmResult<DeepWasmReport> {
        // Analyze WASM binary if provided
        let wasm_analysis = if let Some(ref wasm_path) = request.wasm_path {
            self.wasm_inspector.inspect_file(wasm_path)?
        } else {
            WasmModuleAnalysis::default()
        };

        // Enhanced bytecode analysis (Issue #65)
        let (bytecode_analysis, disassembled_functions, suspicious_patterns) = match request
            .wasm_path
            .as_ref()
            .filter(|_| self.enable_deep_analysis)
        {
            Some(wasm_path) => {
                let (bytecode, functions, patterns) = self.read_bytecode(wasm_path)?;
                (Some(bytecode), Some(functions), Some(patterns))
            }
            None => (None, None, None),
        };

        // Analyze source code for WASM constructs
        let source_metrics =
            self.analyze_source_code(&request.source_path, request.language.clone())?;

        // Parse DWARF debug information if provided
        let dwarf_entries = if let Some(ref dwarf_path) = request.dwarf_path {
            let dwarf_data =
                fs::read(dwarf_path).map_err(crate::services::deep_wasm::DeepWasmError::Io)?;
            self.dwarf_parser
                .parse_dwarf_sections(&dwarf_data, None, None)?
        } else {
            vec![]
        };

        // Parse source map if provided
        let source_map_entries = if let Some(ref source_map_path) = request.source_map_path {
            self.source_map_handler.parse_source_map(source_map_path)?
        } else {
            vec![]
        };

        // Create source-to-WASM correlations
        let correlations = if !dwarf_entries.is_empty() || !source_map_entries.is_empty() {
            self.correlation_engine
                .correlate(&dwarf_entries, &source_map_entries)?
        } else {
            vec![]
        };

        let quality_results = self.quality_gates.evaluate(&wasm_analysis)?;

        Ok(DeepWasmReport {
            project_name: request
                .source_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_string(),
            timestamp: jiff::Timestamp::now().to_string(),
            pmat_version: env!("CARGO_PKG_VERSION").to_string(),
            pipeline_overview: PipelineOverview {
                source_language: request.language,
                source_version: String::new(),
                target: "wasm32-unknown-unknown".to_string(),
                optimization_level: String::new(),
                debug_symbols: Some(if dwarf_entries.is_empty() {
                    "none".to_string()
                } else {
                    format!("{} DWARF entries", dwarf_entries.len())
                }),
            },
            source_metrics,
            wasm_module_analysis: wasm_analysis,
            correlations,
            type_flows: vec![],
            hotspots: vec![],
            quality_gate_results: quality_results,
            bytecode_analysis,
            disassembled_functions,
            suspicious_patterns,
        })
    }

    /// The bytecode of a module. A function is disassembled if it is exported or complex.
    fn read_bytecode(
        &self,
        wasm_path: &Path,
    ) -> DeepWasmResult<(
        ModuleBytecodeAnalysis,
        Vec<DisassembledFunction>,
        Vec<InstructionPattern>,
    )> {
        let wasm_bytes =
            fs::read(wasm_path).map_err(crate::services::deep_wasm::DeepWasmError::Io)?;
        let bytecode = self.bytecode_analyzer.analyze(&wasm_bytes)?;
        let mut functions = Vec::new();
        let mut patterns = Vec::new();

        let payloads = wasmparser::Parser::new(0).parse_all(&wasm_bytes);
        let bodies = payloads.filter_map(|payload| match payload {
            Ok(wasmparser::Payload::CodeSectionEntry(body)) => Some(body),
            _ => None,
        });
        for (index, body) in bodies.enumerate() {
            let analysis = bytecode
                .functions
                .iter()
                .find(|f| f.function_index as usize == index);
            let worth_it =
                |f: &&FunctionAnalysis| f.is_exported || f.complexity.cyclomatic_complexity > 10;
            if let Some(function) = analysis.filter(worth_it) {
                let result = self.disassembler.disassemble_function(
                    function.function_index,
                    function.name.clone(),
                    &body,
                )?;
                patterns.extend(self.disassembler.detect_patterns(&result.instructions));
                functions.push(result);
            }
        }
        Ok((bytecode, functions, patterns))
    }

    /// Analyze source code for WASM-specific constructs
    fn analyze_source_code(
        &self,
        source_path: &Path,
        language: SourceLanguage,
    ) -> DeepWasmResult<SourceMetrics> {
        let source_code = fs::read_to_string(source_path)
            .map_err(crate::services::deep_wasm::DeepWasmError::Io)?;
        match language {
            SourceLanguage::Rust => rust_metrics(&source_code),
            SourceLanguage::Ruchy => Ok(ruchy_metrics(&source_code)),
        }
    }
}

fn rust_metrics(source_code: &str) -> DeepWasmResult<SourceMetrics> {
    let syntax_tree = syn::parse_file(source_code).map_err(|e| {
        crate::services::deep_wasm::DeepWasmError::Analysis(format!(
            "Failed to parse Rust source: {e}"
        ))
    })?;
    let boundary = rust_wasm_analyzer::analyze_wasm_constructs(&syntax_tree).boundary_functions;
    let functions = syntax_tree.items.iter().map(|item| match item {
        syn::Item::Fn(_) => 1,
        syn::Item::Impl(block) => {
            let is_function = |item: &&syn::ImplItem| matches!(item, syn::ImplItem::Fn(_));
            block.items.iter().filter(is_function).count()
        }
        _ => 0,
    });
    Ok(SourceMetrics {
        lines_of_code: source_code.lines().count(),
        function_count: functions.sum(),
        // An estimate from the functions at the WASM boundary.
        max_complexity: boundary
            .iter()
            .map(|f| if f.has_unsafe { 5 } else { 3 })
            .max()
            .unwrap_or(0),
        wasm_boundary_functions: boundary.len(),
    })
}

/// Counts declarations such as `fun name(..)`. The boundary to WASM is not read.
fn ruchy_metrics(source_code: &str) -> SourceMetrics {
    let is_function = |line: &&str| {
        (line.starts_with("fun ") || line.starts_with("async fun ")) && line.contains('(')
    };
    let functions: Vec<&str> = source_code
        .lines()
        .map(str::trim)
        .filter(is_function)
        .collect();
    let estimate = |line: &&str| {
        if line.contains("unsafe") || line.contains("async") {
            5
        } else {
            3
        }
    };
    SourceMetrics {
        lines_of_code: source_code.lines().count(),
        function_count: functions.len(),
        max_complexity: functions.iter().map(estimate).max().unwrap_or(0),
        wasm_boundary_functions: 0,
    }
}

impl Default for DeepWasmService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::deep_wasm::SourceLanguage;
    use std::path::PathBuf;

    #[test]
    fn test_service_creation() {
        let _service = DeepWasmService::new();
    }

    #[test]
    fn test_service_with_custom_gates() {
        let gates = WasmQualityGates::new();
        let _service = DeepWasmService::new().with_quality_gates(gates);
    }

    #[tokio::test]
    #[ignore] // Five Whys: Process-global CWD modification causes race conditions under parallel execution
              // Root cause: std::env::set_current_dir() is process-wide, not thread-local
              // Fix attempted: RAII CwdGuard failed because current_dir() fails if CWD deleted
              // Decision: Mark as #[ignore] - unsuitable for parallel test execution
              // Run manually: cargo test test_analyze_minimal_request -- --ignored --test-threads=1
    async fn test_analyze_minimal_request() {
        let service = DeepWasmService::new();
        let request = DeepWasmAnalysisRequest {
            source_path: PathBuf::from("tests/fixtures/test.rs"),
            wasm_path: None,
            dwarf_path: None,
            source_map_path: None,
            language: SourceLanguage::Rust,
        };

        let result = service.analyze(request).await;
        assert!(result.is_ok());
        let report = result.unwrap();
        assert!(!report.project_name.is_empty());
    }

    #[tokio::test]
    #[ignore] // Five Whys: Process-global CWD modification causes race conditions under parallel execution
              // Root cause: std::env::set_current_dir() is process-wide, not thread-local
              // Fix attempted: RAII CwdGuard failed because current_dir() fails if CWD deleted
              // Decision: Mark as #[ignore] - unsuitable for parallel test execution
              // Run manually: cargo test test_analyze_ruchy_file -- --ignored --test-threads=1
    async fn test_analyze_ruchy_file() {
        let service = DeepWasmService::new();
        let request = DeepWasmAnalysisRequest {
            source_path: PathBuf::from("tests/fixtures/deep_wasm_ruchy_test.ruchy"),
            wasm_path: None,
            dwarf_path: None,
            source_map_path: None,
            language: SourceLanguage::Ruchy,
        };

        let result = service.analyze(request).await;
        assert!(result.is_ok());
        let report = result.unwrap();

        // Verify report has correct language
        assert_eq!(
            report.pipeline_overview.source_language,
            SourceLanguage::Ruchy
        );

        // Verify source metrics were calculated
        assert!(report.source_metrics.lines_of_code > 0);
        assert_eq!(report.source_metrics.function_count, 3); // fibonacci, factorial, fetch_data
        assert!(report.source_metrics.max_complexity > 0);

        // Phase 1: No WASM boundary analysis for Ruchy yet
        assert_eq!(report.source_metrics.wasm_boundary_functions, 0);
    }
}
