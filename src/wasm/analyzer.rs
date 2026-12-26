#![cfg_attr(coverage_nightly, coverage(off))]
//! Streaming WASM analysis pipeline implementation

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use wasmparser::{Parser, Payload, Validator};

use super::InstructionMix;
use crate::wasm::security::{PatternDetector, VulnerabilityMatch};

/// Core WASM analyzer with streaming analysis capabilities
pub struct WasmAnalyzer {
    parser: Parser,

    validator: Validator,
    instruction_profiler: InstructionProfiler,
    pattern_detector: PatternDetector,
    security_auditor: SecurityAuditor,
}

impl WasmAnalyzer {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Result<Self> {
        Ok(Self {
            parser: Parser::new(0),
            validator: Validator::new(),
            instruction_profiler: InstructionProfiler::new(),
            pattern_detector: PatternDetector::new(),
            security_auditor: SecurityAuditor::new(),
        })
    }

    /// Analyze WASM binary and return simplified result
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze(&self, binary: &[u8]) -> Result<AnalysisResult> {
        let analysis = self.analyze_streaming(binary)?;
        let memory = super::profiler::declared_memory(binary)?;
        Ok(AnalysisResult {
            // `Analysis` has the size of the code and the number of memories only.
            binary_size: binary.len(),
            memory_pages: memory.map_or(0, |memory| memory.initial as u32),
            ..AnalysisResult::from(analysis)
        })
    }

    /// Analyze WASM binary using streaming pipeline
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_streaming(&self, binary: &[u8]) -> Result<Analysis> {
        let mut validator = Validator::new();
        let mut profiler = self.instruction_profiler.clone();
        let mut patterns = self.pattern_detector.clone();
        let mut module_info = ModuleInfo::default();

        // Stream through the WASM binary
        for payload in Parser::new(0).parse_all(binary) {
            let payload = payload.context("Failed to parse WASM payload")?;

            // Validate structure
            validator
                .payload(&payload)
                .context("WASM validation failed")?;

            // Extract real module counts, code size, and per-function complexity (#2426)
            module_info.observe_payload(&payload);

            // Profile instructions
            profiler.observe(&payload);

            // Scan for vulnerabilities
            patterns.scan(&payload)?;
        }

        Ok(Analysis {
            module_info,
            instruction_mix: profiler.finalize(),
            vulnerability_patterns: patterns.finalize(),
            security_report: self.security_auditor.audit(binary)?,
        })
    }
}

/// Complete analysis results
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Analysis {
    pub module_info: ModuleInfo,
    pub instruction_mix: InstructionMix,
    pub vulnerability_patterns: Vec<VulnerabilityMatch>,
    pub security_report: SecurityReport,
}

/// Analysis result with key metrics for CLI display
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisResult {
    pub function_count: usize,
    pub instruction_count: usize,
    pub binary_size: usize,
    pub memory_pages: u32,
    pub max_complexity: u32,
    /// The 90th, 95th and 99th percentile of the complexity of the functions
    #[serde(default)]
    pub complexity_percentiles: [u32; 3],
}

impl From<Analysis> for AnalysisResult {
    fn from(analysis: Analysis) -> Self {
        Self {
            function_count: analysis.module_info.num_functions,
            instruction_count: analysis.instruction_mix.total_instructions,
            binary_size: analysis.module_info.code_size,
            memory_pages: analysis.module_info.num_memories as u32,
            max_complexity: analysis.module_info.max_complexity,
            complexity_percentiles: [90, 95, 99]
                .map(|p| analysis.module_info.complexity_percentile(p)),
        }
    }
}

/// Module metadata extracted during streaming validation (#2426)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModuleInfo {
    pub num_functions: usize,
    pub num_imports: usize,
    pub num_exports: usize,
    pub num_tables: usize,
    pub num_memories: usize,
    pub num_globals: usize,
    pub has_start_function: bool,
    pub code_size: usize,
    #[serde(default)]
    pub max_complexity: u32,
    /// The complexity of each function
    #[serde(default)]
    pub complexities: Vec<u32>,
}

fn body_cyclomatic_complexity(body: &wasmparser::FunctionBody<'_>) -> u32 {
    let mut complexity: u32 = 1;
    let Ok(reader) = body.get_operators_reader() else {
        return complexity;
    };
    for op in reader.into_iter().flatten() {
        if matches!(
            op,
            wasmparser::Operator::If { .. }
                | wasmparser::Operator::Loop { .. }
                | wasmparser::Operator::BrIf { .. }
                | wasmparser::Operator::BrTable { .. }
                | wasmparser::Operator::Select
                | wasmparser::Operator::TypedSelect { .. }
        ) {
            complexity = complexity.saturating_add(1);
        }
    }
    complexity
}

impl ModuleInfo {
    fn from_validator(_validator: Validator) -> Self {
        Self::default()
    }

    /// The smallest complexity that `percent` of the functions do not exceed; 0 without functions.
    fn complexity_percentile(&self, percent: usize) -> u32 {
        let mut sorted = self.complexities.clone();
        sorted.sort_unstable();
        let rank = (sorted.len() * percent).div_ceil(100);
        rank.checked_sub(1).map_or(0, |at| sorted[at])
    }

    fn observe_counts(&mut self, payload: &Payload<'_>) {
        if let Payload::FunctionSection(r) = payload {
            self.num_functions += r.count() as usize;
        } else if let Payload::ImportSection(r) = payload {
            self.num_imports += r.count() as usize;
        } else if let Payload::ExportSection(r) = payload {
            self.num_exports += r.count() as usize;
        } else if let Payload::TableSection(r) = payload {
            self.num_tables += r.count() as usize;
        }
    }

    fn observe_payload(&mut self, payload: &Payload<'_>) {
        self.observe_counts(payload);
        match payload {
            Payload::MemorySection(r) => self.num_memories += r.count() as usize,
            Payload::GlobalSection(r) => self.num_globals += r.count() as usize,
            Payload::StartSection { .. } => self.has_start_function = true,
            Payload::CodeSectionEntry(body) => {
                let range = body.range();
                self.code_size += range.end.saturating_sub(range.start) as usize;
                let complexity = body_cyclomatic_complexity(body);
                self.max_complexity = self.max_complexity.max(complexity);
                self.complexities.push(complexity);
            }
            _ => {}
        }
    }
}

// --- Instruction profiling and operator categorization ---
include!("analyzer_profiling.rs");

// --- Security auditing and vulnerability checks ---
include!("analyzer_security.rs");

// --- Core tests: property, analyzer, analysis, profiler ---
include!("analyzer_tests.rs");

// --- Security and operator categorization tests ---
include!("analyzer_tests_security.rs");
