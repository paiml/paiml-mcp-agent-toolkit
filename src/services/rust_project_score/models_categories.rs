// ============================================================================
// CategoryScores - 6 Scoring Categories
// ============================================================================

fn default_applicable() -> bool {
    true
}




// ============================================================================
// CategoryScore - Individual Category Metrics
// ============================================================================

/// Score for an individual category
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryScore {
    /// Points earned
    pub earned: f64,

    /// Maximum possible points
    pub max: f64,

    /// Whether this category is applicable to the project type.
    /// Non-applicable categories (e.g., Rust Tooling for a pure Lean project)
    /// are excluded from normalized grade calculation.
    #[serde(default = "default_applicable")]
    pub applicable: bool,
}

impl CategoryScore {
    /// Create a new category score (applicable by default)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(earned: f64, max: f64) -> Self {
        Self {
            earned,
            max,
            applicable: true,
        }
    }

    /// Create a non-applicable score (scorer errored / not relevant)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn not_applicable(max: f64) -> Self {
        Self {
            earned: 0.0,
            max,
            applicable: false,
        }
    }

    /// Calculate percentage (0-100)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn percentage(&self) -> f64 {
        if self.max == 0.0 {
            0.0
        } else {
            (self.earned / self.max) * 100.0
        }
    }

    /// Check if category has perfect score
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn is_perfect(&self) -> bool {
        (self.earned - self.max).abs() < 0.01
    }
}

