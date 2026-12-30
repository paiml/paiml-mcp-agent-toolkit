//! In-process W3C SHACL 1.0 & ontology verification seam (PMAT-SHACL-001).

pub mod engine_ontology;

#[cfg(test)]
mod tests;

use std::path::Path;

/// Four-level fail-closed exit lattice aligned with PVSHACL-001 (`0 | 1 | 2 | 3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaclVerdict {
    Conforms = 0,
    Violation = 1,
    Malformed = 2,
    Refused = 3,
}

impl ShaclVerdict {
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub const fn worst(self, other: Self) -> Self {
        if (self as u8) >= (other as u8) {
            self
        } else {
            other
        }
    }
}

/// Resource budgets enforced on SHACL evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaclBudgets {
    pub max_steps: usize,
    pub max_depth: usize,
    pub max_rows: usize,
}

impl Default for ShaclBudgets {
    fn default() -> Self {
        Self {
            max_steps: 100_000,
            max_depth: 32,
            max_rows: 50_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShaclSeverity {
    Info,
    Warning,
    Violation,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShaclFinding {
    pub severity: ShaclSeverity,
    pub focus: String,
    pub shape: String,
    pub path: Option<String>,
    pub component: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShaclStats {
    pub triples: usize,
    pub shapes: usize,
    pub focus_nodes: usize,
    pub violations: usize,
    pub warnings: usize,
    pub infos: usize,
    pub nt_sha256: String,
}

/// Result of running DX-3 static safety and parse validation on one SHACL shapes file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaclCheckReport {
    pub verdict: ShaclVerdict,
    pub shapes: usize,
    pub diagnostic: Option<String>,
}

impl ShaclCheckReport {
    #[must_use]
    pub const fn ok(shapes: usize) -> Self {
        Self {
            verdict: ShaclVerdict::Conforms,
            shapes,
            diagnostic: None,
        }
    }

    #[must_use]
    pub fn error(verdict: ShaclVerdict, message: impl Into<String>) -> Self {
        Self {
            verdict,
            shapes: 0,
            diagnostic: Some(message.into()),
        }
    }
}

/// Result of validating an RDF data graph against SHACL shapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaclValidationReport {
    pub verdict: ShaclVerdict,
    pub findings: Vec<ShaclFinding>,
    pub stats: ShaclStats,
    pub diagnostic: Option<String>,
}

impl ShaclValidationReport {
    #[must_use]
    pub fn error(verdict: ShaclVerdict, message: impl Into<String>) -> Self {
        Self {
            verdict,
            findings: Vec::new(),
            stats: ShaclStats::default(),
            diagnostic: Some(message.into()),
        }
    }
}

/// Adapter trait decoupling `pmat` checks from the underlying SHACL engine version.
pub trait ShaclEngine {
    fn check_shapes(&self, shapes_path: &Path) -> ShaclCheckReport;
    fn validate_pair(
        &self,
        shapes_path: &Path,
        data_path: &Path,
        strict: bool,
    ) -> ShaclValidationReport;
    fn validate_strings(
        &self,
        stem: &str,
        shapes_yaml: &str,
        data_nt: &str,
        strict: bool,
    ) -> ShaclValidationReport;
}
