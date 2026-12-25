#![cfg_attr(coverage_nightly, coverage(off))]
//! Quality gate models for the PMAT system

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use crate::cli::analysis_utilities::QualityGateResults;
    use crate::cli::QualityCheckType;

    #[test]
    fn test_quality_check_type_display() {
        assert_eq!(QualityCheckType::Complexity.to_string(), "complexity");
        assert_eq!(QualityCheckType::DeadCode.to_string(), "dead_code");
        assert_eq!(QualityCheckType::Satd.to_string(), "satd");
        assert_eq!(QualityCheckType::Security.to_string(), "security");
        assert_eq!(QualityCheckType::Entropy.to_string(), "entropy");
        assert_eq!(QualityCheckType::Duplicates.to_string(), "duplicates");
        assert_eq!(QualityCheckType::Coverage.to_string(), "coverage");
    }

    #[test]
    fn test_quality_check_type_equality() {
        assert_eq!(QualityCheckType::Complexity, QualityCheckType::Complexity);
        assert_ne!(QualityCheckType::Complexity, QualityCheckType::DeadCode);

        let check1 = QualityCheckType::Satd;
        let check2 = QualityCheckType::Satd;
        assert_eq!(check1, check2);
    }
}
