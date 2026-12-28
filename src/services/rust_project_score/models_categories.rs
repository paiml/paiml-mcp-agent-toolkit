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

    /// The checks that did not run, with their points. `max` leaves these out (GH-2725).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_measured: Vec<String>,
}

/// Adds up the checks of a category. One without a result gives no points, takes its own
/// out of the maximum, and is named.
#[derive(Default)]
pub(crate) struct Tally {
    earned: f64,
    unmeasured: f64,
    not_measured: Vec<String>,
}

impl Tally {
    pub(crate) fn add(&mut self, check: &str, points: f64, measured: Option<f64>) {
        if let Some(earned) = measured {
            self.earned += earned;
        } else {
            self.unmeasured += points;
            self.not_measured.push(format!("{check} ({points} points)"));
        }
    }

    /// `max` is what the category has to give when every check runs.
    pub(crate) fn score(self, max: f64) -> CategoryScore {
        let mut score = CategoryScore::new(self.earned, max - self.unmeasured);
        score.not_measured = self.not_measured;
        score
    }
}

impl CategoryScore {
    /// Create a new category score (applicable by default)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(earned: f64, max: f64) -> Self {
        Self {
            earned,
            max,
            applicable: true,
            not_measured: Vec::new(),
        }
    }

    /// Create a non-applicable score (scorer errored / not relevant)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn not_applicable(max: f64) -> Self {
        Self {
            earned: 0.0,
            max,
            applicable: false,
            not_measured: Vec::new(),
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

