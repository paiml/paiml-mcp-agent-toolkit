// Proof annotation factory methods for RustBorrowChecker
// Included by rust_borrow_checker.rs - no `use` imports or `#!` attributes

// CONFIDENCE: every factory below hardcoded `ConfidenceLevel::High`, so
// `analyze proof-annotations` reported "High confidence: N (100.0%)" for every
// annotation it has ever produced and `--high-confidence-only` filtered nothing
// out — neither measured anything. `High` is documented on the enum as
// "machine-checkable proof", and nothing here is machine checked: pmat never
// invokes rustc, it walks the file with `syn` and each annotation carries an
// explicit list of unverified `assumptions`. That is `Medium` ("sound static
// analysis with assumptions"), and where the evidence is a name match against a
// hardcoded list it is `Low` ("heuristic-based"). The level now follows the
// evidence for each claim.
impl RustBorrowChecker {
    /// Canonical seed for an annotation's id: the site plus the claim.
    ///
    /// DETERMINISM: see `crate::models::unified_ast::derive_annotation_id`.
    /// Every factory below used `Uuid::new_v4()`, so the same annotation about
    /// the same unchanged line got a brand new `annotationId` on every run.
    fn annotation_seed(&self, location: &Location, kind: &str) -> String {
        format!(
            "{}|{}-{}|{}|pmat-{}|{}",
            location.file_path.display(),
            location.span.start.0,
            location.span.end.0,
            kind,
            self.rustc_channel,
            self.rustc_version,
        )
    }

    /// Create memory safety annotation
    fn memory_safety_annotation(&self, location: &Location) -> ProofAnnotation {
        ProofAnnotation {
            annotation_id: crate::models::unified_ast::derive_annotation_id(
                &self.annotation_seed(location, "MemorySafety/BorrowChecker"),
            ),
            property_proven: PropertyType::MemorySafety,
            specification_id: None,
            method: VerificationMethod::BorrowChecker,
            // "pmat-syn-static-analysis", not a compiler that never ran.
            tool_name: format!("pmat-{}", self.rustc_channel),
            tool_version: self.rustc_version.clone(),
            // Static: the signature is not `unsafe fn`. The body is not
            // checked, and the assumptions below are not verified.
            confidence_level: ConfidenceLevel::Medium,
            assumptions: vec![
                "Safe Rust subset".to_string(),
                "No compiler bugs".to_string(),
            ],
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: None,
            date_verified: jiff::Timestamp::now(),
        }
    }

    /// Create thread safety annotation
    fn create_thread_safety_annotation(&self, location: &Location) -> ProofAnnotation {
        ProofAnnotation {
            annotation_id: crate::models::unified_ast::derive_annotation_id(
                &self.annotation_seed(location, "ThreadSafety/BorrowChecker"),
            ),
            property_proven: PropertyType::ThreadSafety,
            specification_id: None,
            method: VerificationMethod::BorrowChecker,
            // "pmat-syn-static-analysis", not a compiler that never ran.
            tool_name: format!("pmat-{}", self.rustc_channel),
            tool_version: self.rustc_version.clone(),
            // Heuristic: `type_likely_implements_send_sync` matches parameter
            // type names against a hardcoded allowlist. No bound is resolved.
            confidence_level: ConfidenceLevel::Low,
            assumptions: vec![
                "Send + Sync bounds satisfied".to_string(),
                "No interior mutability without synchronization".to_string(),
            ],
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: None,
            date_verified: jiff::Timestamp::now(),
        }
    }

    /// Create const fn termination annotation
    fn const_fn_termination(&self, location: &Location) -> ProofAnnotation {
        ProofAnnotation {
            annotation_id: crate::models::unified_ast::derive_annotation_id(
                &self.annotation_seed(location, "Termination/ConstFn"),
            ),
            property_proven: PropertyType::Termination,
            specification_id: None,
            method: VerificationMethod::BorrowChecker,
            // "pmat-syn-static-analysis", not a compiler that never ran.
            tool_name: format!("pmat-{}", self.rustc_channel),
            tool_version: self.rustc_version.clone(),
            // Static: `const fn` in the signature. Const evaluation permits
            // loops, so termination rests on the assumption below.
            confidence_level: ConfidenceLevel::Medium,
            assumptions: vec!["const fn restrictions guarantee termination".to_string()],
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: None,
            date_verified: jiff::Timestamp::now(),
        }
    }

    /// Create auto trait annotation
    #[cfg(all(feature = "rust-ast", feature = "quote"))]
    fn auto_trait_annotation(&self, location: &Location, trait_path: &syn::Path) -> ProofAnnotation {
        let trait_name = quote::quote!(#trait_path).to_string();
        let property = match trait_name.as_str() {
            "Send" | "Sync" => PropertyType::ThreadSafety,
            _ => PropertyType::MemorySafety,
        };

        ProofAnnotation {
            annotation_id: crate::models::unified_ast::derive_annotation_id(
                &self.annotation_seed(location, &format!("AutoTrait/{trait_name}")),
            ),
            property_proven: property,
            specification_id: Some(format!("auto_trait_{trait_name}")),
            method: VerificationMethod::BorrowChecker,
            // "pmat-syn-static-analysis", not a compiler that never ran.
            tool_name: format!("pmat-{}", self.rustc_channel),
            tool_version: self.rustc_version.clone(),
            // Static: a safe `impl <auto trait>` was read out of the AST; the
            // implementation itself is taken on trust.
            confidence_level: ConfidenceLevel::Medium,
            assumptions: vec![format!("{} auto trait implementation", trait_name)],
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: None,
            date_verified: jiff::Timestamp::now(),
        }
    }

    /// Create auto trait annotation without quote
    #[cfg(all(feature = "rust-ast", not(feature = "quote")))]
    fn auto_trait_annotation(&self, location: &Location, trait_path: &syn::Path) -> ProofAnnotation {
        let trait_name = if let Some(segment) = trait_path.segments.last() {
            segment.ident.to_string()
        } else {
            "Unknown".to_string()
        };

        let property = match trait_name.as_str() {
            "Send" | "Sync" => PropertyType::ThreadSafety,
            _ => PropertyType::MemorySafety,
        };

        ProofAnnotation {
            annotation_id: crate::models::unified_ast::derive_annotation_id(
                &self.annotation_seed(location, &format!("AutoTrait/{trait_name}")),
            ),
            property_proven: property,
            specification_id: Some(format!("auto_trait_{}", trait_name)),
            method: VerificationMethod::BorrowChecker,
            // "pmat-syn-static-analysis", not a compiler that never ran.
            tool_name: format!("pmat-{}", self.rustc_channel),
            tool_version: self.rustc_version.clone(),
            // Static: a safe `impl <auto trait>` was read out of the AST; the
            // implementation itself is taken on trust.
            confidence_level: ConfidenceLevel::Medium,
            assumptions: vec![format!("{} auto trait implementation", trait_name)],
            evidence_type: EvidenceType::ImplicitTypeSystemGuarantee,
            evidence_location: None,
            date_verified: jiff::Timestamp::now(),
        }
    }
}
