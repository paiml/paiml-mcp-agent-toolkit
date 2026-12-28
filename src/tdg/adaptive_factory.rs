/// Factory for creating adaptive threshold managers
pub struct AdaptiveThresholdFactory;

impl AdaptiveThresholdFactory {
    /// Create manager with default configuration
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn create_default() -> AdaptiveThresholdManager {
        AdaptiveThresholdManager::new(AdaptiveConfig::default())
    }

}
