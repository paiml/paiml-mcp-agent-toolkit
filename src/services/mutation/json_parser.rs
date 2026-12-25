#![cfg_attr(coverage_nightly, coverage(off))]
//! FIXED Phase Implementation for PMAT-070-002: JSON Parser
//!
//! Parses cargo-mutants JSON output and converts to PMAT mutation report format.
//!
//! ## Actual cargo-mutants v25.3.1 Format
//!
//! cargo-mutants writes to `mutants.out/` directory:
//! - `mutants.json`: List of mutant definitions (no outcomes)
//! - `outcomes.json`: Execution results with outcomes
//!
//! ## Outcome Mapping
//!
//! cargo-mutants summary → PMAT MutantStatus:
//! - `CaughtMutant` → `Killed` (test suite detected the mutant)
//! - `MissedMutant` → `Survived` (test suite missed the mutant)
//! - `Timeout` → `Timeout` (test suite timed out)
//! - `Unviable` → `CompileError` (mutant failed to compile)
//!
//! ## Example
//!
//! ```rust
//! use pmat::services::mutation::json_parser::{CargoMutantsReport, MutantOutcome};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! # let output_dir = std::env::temp_dir().join("pmat_doc_mutation_overview");
//! # std::fs::create_dir_all(&output_dir)?;
//! # std::fs::write(output_dir.join("outcomes.json"), r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"},{"scenario":{"Mutant":{"package":"demo","file":"src/lib.rs","function":{"function_name":"add"},"span":{"start":{"line":10}},"replacement":"()","genre":"FnValue"}},"summary":"CaughtMutant"}]}"#)?;
//! // `output_dir` is a cargo-mutants `mutants.out/` directory holding `outcomes.json`.
//! let report = CargoMutantsReport::from_output_dir(&output_dir)?;
//!
//! assert_eq!(report.mutants.len(), 1);
//! assert_eq!(report.mutants[0].file, "src/lib.rs");
//! assert_eq!(report.mutants[0].outcome, MutantOutcome::Caught);
//! # Ok(())
//! # }
//! ```

use serde::{Deserialize, Serialize};

/// Type alias for Result with boxed error
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// cargo-mutants JSON report structure
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CargoMutantsReport {
    /// List of mutants from cargo-mutants
    pub mutants: Vec<CargoMutant>,
}

/// Individual mutant from cargo-mutants
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CargoMutant {
    /// Mutation outcome (caught, missed, timeout, unviable)
    pub outcome: MutantOutcome,

    /// Source file path
    pub file: String,

    /// Function name (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,

    /// Line number where mutation occurred
    pub line: usize,

    /// Replacement text (optional - cargo-mutants may include this)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
}

/// Mutation outcome from cargo-mutants
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MutantOutcome {
    /// Test suite detected the mutant (good!)
    Caught,

    /// Test suite missed the mutant (test gap!)
    Missed,

    /// Test suite timed out
    Timeout,

    /// Mutant failed to compile
    Unviable,
}

// ============================================================================
// Actual cargo-mutants v25.3.1 JSON Format Structs
// ============================================================================

/// Actual outcomes.json structure from cargo-mutants
#[derive(Debug, Deserialize)]
struct OutcomesFile {
    outcomes: Vec<Outcome>,
}

/// Individual outcome entry
#[derive(Debug, Deserialize)]
struct Outcome {
    scenario: ScenarioType,
    summary: String,
}

/// Scenario can be either "Baseline" or {"Mutant": {...}}
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ScenarioType {
    Baseline(String),
    Mutant {
        #[serde(rename = "Mutant")]
        mutant: MutantDefinition,
    },
}

/// Mutant definition from outcomes.json (embedded in scenario)
#[derive(Debug, Deserialize)]
struct MutantDefinition {
    package: String,
    file: String,
    function: FunctionInfo,
    span: SpanInfo,
    replacement: String,

    genre: String,
}

/// Function information
#[derive(Debug, Deserialize)]
struct FunctionInfo {
    function_name: String,
}

/// Span information (line/column range)
#[derive(Debug, Deserialize)]
struct SpanInfo {
    start: Position,
}

/// Position in file
#[derive(Debug, Deserialize)]
struct Position {
    line: usize,
}

impl CargoMutantsReport {
    /// Parse cargo-mutants output from directory (ACTUAL v25.3.1 format)
    ///
    /// Reads `outcomes.json` from the cargo-mutants output directory and
    /// converts it to PMAT mutation report format.
    ///
    /// # Arguments
    /// * `dir` - Path to `mutants.out/` directory
    ///
    /// # Returns
    /// * `Ok(CargoMutantsReport)` - Successfully parsed report
    /// * `Err(...)` - Parse error with description
    ///
    /// # Example
    /// ```rust
    /// use pmat::services::mutation::json_parser::{CargoMutantsReport, MutantOutcome};
    ///
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// # let output_dir = std::env::temp_dir().join("pmat_doc_from_output_dir");
    /// # std::fs::create_dir_all(&output_dir)?;
    /// # std::fs::write(output_dir.join("outcomes.json"), r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"},{"scenario":{"Mutant":{"package":"demo","file":"src/lib.rs","function":{"function_name":"add"},"span":{"start":{"line":10}},"replacement":"()","genre":"FnValue"}},"summary":"CaughtMutant"}]}"#)?;
    /// // `output_dir` is a cargo-mutants `mutants.out/` directory holding `outcomes.json`.
    /// let report = CargoMutantsReport::from_output_dir(&output_dir)?;
    ///
    /// // The `Baseline` scenario is skipped; only real mutants are returned.
    /// assert_eq!(report.mutants.len(), 1);
    /// assert_eq!(report.mutants[0].file, "src/lib.rs");
    /// assert_eq!(report.mutants[0].line, 10);
    /// assert_eq!(report.mutants[0].outcome, MutantOutcome::Caught);
    /// # Ok(())
    /// # }
    /// ```
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn from_output_dir(dir: &std::path::Path) -> Result<Self> {
        // Read outcomes.json
        let outcomes_path = dir.join("outcomes.json");
        let outcomes_json = std::fs::read_to_string(&outcomes_path)
            .map_err(|e| format!("Failed to read outcomes.json: {}", e))?;

        // Parse outcomes file
        let outcomes_file: OutcomesFile = serde_json::from_str(&outcomes_json)
            .map_err(|e| format!("Failed to parse outcomes.json: {}", e))?;

        // Extract mutants from outcomes
        let mut mutants = Vec::new();
        for outcome in outcomes_file.outcomes {
            // Skip baseline scenario
            if let ScenarioType::Mutant { mutant } = outcome.scenario {
                // Map cargo-mutants summary to our outcome enum
                let outcome_type = match outcome.summary.as_str() {
                    "CaughtMutant" => MutantOutcome::Caught,
                    "MissedMutant" => MutantOutcome::Missed,
                    "Timeout" => MutantOutcome::Timeout,
                    _ => MutantOutcome::Unviable, // Includes "Unviable" and unknown
                };

                mutants.push(CargoMutant {
                    outcome: outcome_type,
                    file: mutant.file,
                    function: Some(mutant.function.function_name),
                    line: mutant.span.start.line,
                    replacement: Some(mutant.replacement),
                });
            }
        }

        Ok(CargoMutantsReport { mutants })
    }

    /// Calculate mutation score (percentage of caught mutants)
    ///
    /// # Returns
    /// Mutation score as a percentage (0.0 - 100.0)
    ///
    /// # Example
    /// ```rust
    /// # #![allow(deprecated)]
    /// use pmat::services::mutation::json_parser::CargoMutantsReport;
    ///
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let json = r#"{"mutants": [
    ///     {"outcome": "caught", "file": "src/lib.rs", "line": 10},
    ///     {"outcome": "missed", "file": "src/lib.rs", "line": 20}
    /// ]}"#;
    /// let report = CargoMutantsReport::from_json(json)?;
    /// assert_eq!(report.mutation_score(), 50.0);
    /// # Ok(())
    /// # }
    /// ```
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "score_range")]
    pub fn mutation_score(&self) -> f64 {
        if self.mutants.is_empty() {
            return 0.0;
        }

        let caught = self.count_by_outcome(MutantOutcome::Caught);
        (caught as f64 / self.mutants.len() as f64) * 100.0
    }

    /// Count mutants by outcome
    ///
    /// # Arguments
    /// * `outcome` - The outcome to count
    ///
    /// # Returns
    /// Number of mutants with the given outcome
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn count_by_outcome(&self, outcome: MutantOutcome) -> usize {
        self.mutants.iter().filter(|m| m.outcome == outcome).count()
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::mutation::MutantStatus;
    use std::path::PathBuf;
}
