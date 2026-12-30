//! In-process W3C SHACL 1.0 & ontology static safety seam (PMAT-SHACL-001 Slice S1a).

pub mod engine_ontology;

#[cfg(test)]
mod tests;

use std::path::Path;

/// Fail-closed exit lattice for DX-3 static shape checking (`0 | 2 | 3`, PMAT-SHACL-001 §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaclVerdict {
    Conforms = 0,
    Malformed = 2,
    Refused = 3,
}

impl ShaclVerdict {
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        self as u8
    }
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

/// Adapter trait decoupling `pmat` checks from the underlying SHACL engine version.
pub trait ShaclEngine {
    fn check_shapes(&self, shapes_path: &Path) -> ShaclCheckReport;
}
