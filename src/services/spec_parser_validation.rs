
/// Validation status (Popperian)
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ValidationStatus {
    /// Criterion proven true through evidence
    Proven,
    /// Could not be validated (remains false per Popper)
    Unfalsified,
    /// Validation explicitly failed
    Falsified,
    /// Cannot be automatically validated
    ManualRequired,
    /// Skipped (not applicable)
    Skipped,
}

