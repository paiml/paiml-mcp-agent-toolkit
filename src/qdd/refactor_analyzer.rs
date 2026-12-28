// Code quality analyzer methods
// Included by refactor.rs — shares parent module scope

impl CodeAnalyzer {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new(_profile: QualityProfile) -> Self {
        Self {}
    }

}
