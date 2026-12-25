//! Formatting functions for proof annotations to reduce complexity

#![cfg_attr(coverage_nightly, coverage(off))]

// Tests split for file health compliance (CB-040)

#[cfg(test)]
mod proof_annotation_formatter_tests {
    //! Covers proof_annotation_formatter/mod.rs (37 uncov on broad, 0% cov).
    use crate::models::unified_ast::{
        BytePos, ConfidenceLevel, EvidenceType, Location, ProofAnnotation, PropertyType, Span,
        VerificationMethod,
    };
    use chrono::Utc;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn loc() -> Location {
        Location {
            file_path: PathBuf::from("src/a.rs"),
            span: Span {
                start: BytePos(10),
                end: BytePos(50),
            },
        }
    }

    fn ann_with(
        confidence: ConfidenceLevel,
        method: VerificationMethod,
        property: PropertyType,
        assumptions: Vec<String>,
    ) -> ProofAnnotation {
        ProofAnnotation {
            annotation_id: Uuid::new_v4(),
            property_proven: property,
            specification_id: Some("spec-001".into()),
            method,
            tool_name: "test-tool".into(),
            tool_version: "1.0".into(),
            confidence_level: confidence,
            assumptions,
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: None,
            date_verified: Utc::now(),
        }
    }

    fn high_conf_ann() -> ProofAnnotation {
        ann_with(
            ConfidenceLevel::High,
            VerificationMethod::BorrowChecker,
            PropertyType::MemorySafety,
            vec![],
        )
    }

    // ── format_confidence_stats ──

    // ── format_method_stats ──

    // ── format_property_stats ──

    // ── group_by_file ──

    // ── format_single_proof ──
}
