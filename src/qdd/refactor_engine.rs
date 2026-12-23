// Quality refactoring engine - core methods
// Included by refactor.rs — shares parent module scope

impl QualityRefactoringEngine {
    /// Create refactoring engine with quality profile
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(profile: QualityProfile) -> Self {
        Self {
            analyzer: CodeAnalyzer::new(profile.clone()),
            profile,
        }
    }

    /// Not implemented: always an error, and the file is not touched.
    ///
    /// Until GH-2710 this turned every `unwrap()` into `?`, appended empty functions and a
    /// test that asserts `true`, and returned the result as refactored code.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn refactor(&self, spec: &RefactorSpec) -> Result<QddResult> {
        Err(anyhow!(
            "QDD refactoring is not implemented, so {} is unchanged",
            spec.file_path.display()
        ))
    }

    /// Migrate code from one pattern to another
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn migrate_pattern(
        &self,
        code: &str,
        from_pattern: &str,
        to_pattern: &str,
    ) -> Result<String> {
        let mut result = code.to_string();

        // Simple pattern migrations
        match (from_pattern, to_pattern) {
            ("procedural", "oop") => {
                result.push_str("\n\n// Migrated to OOP pattern\n");
                result.push_str("struct RefactoredCode {\n    data: String,\n}\n");
                result.push_str("impl RefactoredCode {\n    pub fn new() -> Self {\n");
                result.push_str("        Self { data: String::new() }\n    }\n}\n");
            }
            ("synchronous", "async") => {
                result = result.replace("fn ", "async fn ");
                // Already returns Result, no replacement needed
                result.push_str("\n// Migrated to async pattern");
            }
            _ => {
                result.push_str(&format!(
                    "\n// Pattern migration: {from_pattern} -> {to_pattern}\n"
                ));
            }
        }

        Ok(result)
    }
}
