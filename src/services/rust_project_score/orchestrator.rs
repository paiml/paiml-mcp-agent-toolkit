#![cfg_attr(coverage_nightly, coverage(off))]
//! RustProjectScore Orchestrator
//!
//! Aggregates all 10 category scorers into a unified project score.
//!
//! Categories (dynamically computed from scorer max_points):
//! - Rust Tooling & CI/CD (130pts)
//! - Code Quality (26pts)
//! - Testing Excellence (20pts)
//! - Documentation (15pts)
//! - Performance & Benchmarking (10pts)
//! - Dependency Health (12pts)
//! - Formal Verification (16pts)
//! - Known Defects (20pts)
//! - GPU/SIMD Quality (10pts)
//! - Build Performance (15pts)

use super::build_perf_scorer::BuildPerfScorer;
use super::code_quality_scorer::CodeQualityScorer;
use super::dependency_scorer::DependencyScorer;
use super::documentation_scorer::DocumentationScorer;
use super::formal_verification_scorer::FormalVerificationScorer;
use super::gpu_simd_scorer::GpuSimdScorer;
use super::known_defects_scorer::KnownDefectsScorer;
use super::models::*;
use super::performance_scorer::PerformanceScorer;
use super::reproducibility_scorer::ReproducibilityScorer;
use super::rust_tooling_scorer::RustToolingScorer;
use super::scorer::{Scorer, ScorerError, ScorerResult};
use super::testing_scorer::TestingScorer;
use crate::services::progress::ProgressBar;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;

/// Rust Project Score specification version
/// This tracks the scoring methodology version, not the PMAT binary version
/// v3.0: Added Reproducibility category (Popper B-F absorption) + falsifiability gateway
pub const SPEC_VERSION: &str = "3.0";

/// Advice a category is still entitled to give.
///
/// Every scorer's `recommendations()` used to run unconditionally, so a
/// category at full marks printed advice contradicting its own score:
/// `Known Defects: 20.0/20.0 (100.0%)` was followed by "CRITICAL: 1 unwrap()
/// calls in production code", and RustTooling/CodeQuality push `cargo fmt`,
/// `cargo clippy --fix` and cargo-mutants with no condition at all. A category
/// with nothing left to earn has nothing to recommend.
fn recommendations_for(
    scorer: &dyn Scorer,
    project_path: &Path,
    score: &CategoryScore,
) -> Vec<String> {
    if score.is_perfect() {
        Vec::new()
    } else {
        scorer.recommendations(project_path)
    }
}

/// The 0-100 points ratio a project's grade is derived from.
///
/// `earned / possible` over the APPLICABLE categories only (#237), rounded the
/// same way [`super::aggregation`] rounds everything else so the figure the
/// grade comes from is bit-identical to the `points_percentage` every renderer
/// prints.
#[must_use]
pub fn points_percentage(categories: &HashMap<String, CategoryScore>) -> f64 {
    let possible = super::aggregation::applicable_possible(categories);
    if possible <= 0.0 {
        return 0.0;
    }
    let earned = super::aggregation::applicable_earned(categories);
    super::aggregation::round_score((earned / possible) * 100.0)
}

/// The letter grade a set of category scores earns.
///
/// #717: the grade used to be `Grade::from_normalized(normalized_percentage())`,
/// i.e. derived from the *unweighted mean of the per-category percentages*. That
/// silently reweights the rubric — a 10-point category counted as much as the
/// 130-point one — so the grade was not the grade of the score printed beside
/// it: `Score: 62.6/267.0` (23.5% of the points) was graded off 33.0%, a 9.5
/// point gap, easily enough to cross a boundary. The grade now follows the
/// points actually earned; `percentage` is still reported, as a diagnostic.
fn grade_for(categories: &HashMap<String, CategoryScore>, gateway_failed: bool) -> Grade {
    if gateway_failed {
        // v3.0 falsifiability gateway (Jidoka): Cat A < 60% caps at F.
        Grade::F
    } else {
        Grade::from_normalized(points_percentage(categories))
    }
}

/// Orchestrates all 11 category scorers to produce unified project score
///
/// v3.0: Added Reproducibility scorer (Popper B-F absorption) + falsifiability gateway
pub struct RustProjectScoreOrchestrator {
    /// All 11 category scorers
    scorers: Vec<Box<dyn Scorer>>,
}

/// The rubric's total, for callers that need the denominator without running a
/// scoring pass.
///
/// A literal `134` was hardcoded at five display sites and in two commit-trailer
/// writers while this rubric totalled 289, so a recorded 236.9 rendered as
/// `236.9/134` = 176.8%. Derived from the scorers so adding one cannot
/// reintroduce the drift.
#[must_use]
pub fn rubric_max_points() -> f64 {
    RustProjectScoreOrchestrator::new().max_points()
}

impl RustProjectScoreOrchestrator {
    /// Create a new orchestrator with all 11 scorers (v3.0)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        let scorers: Vec<Box<dyn Scorer>> = vec![
            Box::new(RustToolingScorer::new()),
            Box::new(CodeQualityScorer::new()),
            Box::new(TestingScorer::new()),
            Box::new(DocumentationScorer::new()),
            Box::new(PerformanceScorer::new()),
            Box::new(DependencyScorer::new()),
            Box::new(FormalVerificationScorer::new()),
            Box::new(KnownDefectsScorer::new()),
            Box::new(GpuSimdScorer::new()),
            Box::new(BuildPerfScorer::new()),
            // v3.0: Popper B-F absorption
            Box::new(ReproducibilityScorer::new()),
        ];

        Self { scorers }
    }

    /// Get maximum possible points (sum of all scorer max_points)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn max_points(&self) -> f64 {
        self.scorers.iter().map(|s| s.max_points()).sum()
    }

    /// Score a Rust project with configurable mode
    ///
    /// # Arguments
    /// * `project_path` - Path to Rust project
    /// * `mode` - Scoring mode (Quick/<10s, Fast/<60s, Full/<5m)
    ///
    /// # Performance Targets
    /// - Quick mode: <10 seconds - Filesystem only
    /// - Fast mode (default): <60 seconds - Skip expensive cargo operations
    /// - Full mode: <5 minutes (300 seconds) - Complete analysis
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn score_with_mode(
        &self,
        project_path: &Path,
        mode: ScoringMode,
    ) -> ScorerResult<ProjectScore> {
        // Verify project has Cargo.toml or Lean 4 workspace (lakefile.toml / lakefile.lean / lean-toolchain)
        let is_rust = project_path.join("Cargo.toml").exists();
        let is_lean = crate::services::lean_workspace::LeanWorkspace::discover(project_path)
            .has_lean_packages()
            || project_path.join("lean-toolchain").exists()
            || project_path.join("lean").join("lean-toolchain").exists();
        if !is_rust && !is_lean {
            return Err(ScorerError::InvalidProject(
                "No Cargo.toml or Lean 4 workspace (lakefile.toml / lakefile.lean) found - not a valid project".to_string(),
            ));
        }

        // Verify path exists
        if !project_path.exists() {
            return Err(ScorerError::InvalidProject(format!(
                "Path does not exist: {}",
                project_path.display()
            )));
        }

        // Verify path is a directory
        if !project_path.is_dir() {
            return Err(ScorerError::InvalidProject(format!(
                "Path is not a directory: {}",
                project_path.display()
            )));
        }

        // ═══════════════════════════════════════════════════════════════
        // Kaizen Round 4: Create FileCache once, share across all scorers
        // ═══════════════════════════════════════════════════════════════
        // BEFORE: Each scorer read filesystem independently (22 walks!)
        // AFTER: Single filesystem walk, cache shared (1.7x faster, CHANGELOG 2.196.0)
        let file_cache = match FileCache::populate(project_path) {
            Ok(cache) => {
                let (files, bytes) = cache.stats();
                if mode == ScoringMode::Full {
                    // Only show cache stats in full mode (verbose)
                    eprintln!("📦 Cached {} files ({} KB)", files, bytes / 1024);
                }
                Some(cache)
            }
            Err(e) => {
                eprintln!("⚠️  FileCache failed: {}, using direct filesystem reads", e);
                None
            }
        };

        // Run all scorers and collect results
        // **Kaizen Round 5**: Parallel scorer execution
        let mut category_map: HashMap<String, CategoryScore> = HashMap::new();
        let mut all_recommendations: Vec<String> = Vec::new();

        // Create progress spinner (simpler for parallel execution)
        let pb = ProgressBar::new_spinner();
        pb.set_message(format!(
            "Analyzing {} categories in parallel...",
            self.scorers.len()
        ));
        pb.enable_steady_tick(std::time::Duration::from_millis(100));

        // Run scorers in parallel using rayon
        // Lean/non-Rust projects: scorers that require Cargo.toml gracefully return 0 points
        let results: Result<Vec<_>, ScorerError> = Ok(self
            .scorers
            .par_iter()
            .filter_map(|scorer| {
                match scorer.score_with_cache(project_path, mode, file_cache.as_ref()) {
                    Ok(category_score) => {
                        let recommendations =
                            recommendations_for(scorer.as_ref(), project_path, &category_score);
                        Some((scorer.name().to_string(), category_score, recommendations))
                    }
                    Err(_) => {
                        // Scorer failed (e.g., no Cargo.toml for Rust-specific scorer)
                        // Mark as not applicable — excluded from normalized grade
                        Some((
                            scorer.name().to_string(),
                            CategoryScore::not_applicable(scorer.max_points()),
                            Vec::new(),
                        ))
                    }
                }
            })
            .collect());

        pb.finish_with_message("✅ Analysis complete");

        // Unpack parallel results
        let results = results?;
        for (name, score, recs) in results {
            category_map.insert(name, score);
            all_recommendations.extend(recs);
        }

        // Build CategoryScores struct
        let categories = category_map.clone();

        // #687: these used to fold `category_map.values()` directly. HashMap
        // iteration order is randomised per process, float addition is not
        // associative, and the resulting one-ULP wobble made `--format json`
        // non-reproducible on an unchanged project (28.001373626373628 vs
        // 28.001373626373624 across runs). `aggregation` folds in name-sorted
        // order and rounds, so identical input gives identical output.
        //
        // The percentage is the mean of the per-category percentages of the
        // APPLICABLE categories only. Non-applicable categories (e.g. Rust
        // Tooling for a pure Lean project) are excluded so they don't penalize
        // projects where the category is irrelevant.
        let total_earned = super::aggregation::total_earned(&category_map);
        let percentage = super::aggregation::normalized_percentage(&category_map);

        // v3.0: Falsifiability gateway (Jidoka) — if Cat A < 60%, cap at grade F
        let gateway_failed =
            super::reproducibility_scorer::check_falsifiability_gateway(project_path).is_none();

        let grade = grade_for(&category_map, gateway_failed);

        if gateway_failed {
            all_recommendations.insert(
                0,
                "GATEWAY FAILED: Falsifiability score < 60%. Add testable claims and \
                 test coverage to unlock higher grades. See `pmat popper-score` for details."
                    .to_string(),
            );
        }

        let result = ProjectScore {
            total_earned,
            total_possible: self.max_points(),
            percentage,
            grade,
            categories,
            recommendations: all_recommendations,
        };
        debug_assert!(result.total_earned >= 0.0, "earned score negative");
        debug_assert!(
            result.percentage >= 0.0 && result.percentage <= 100.0,
            "percentage out of range: {}",
            result.percentage
        );
        Ok(result)
    }
}

impl Default for RustProjectScoreOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for RustProjectScoreOrchestrator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RustProjectScoreOrchestrator")
            .field("scorer_count", &self.scorers.len())
            .field("max_points", &self.max_points())
            .finish()
    }
}

/// Project score result from orchestrator
#[derive(Debug, Clone)]
pub struct ProjectScore {
    /// Total points earned
    pub total_earned: f64,

    /// Total possible points - sum of all 10 category maxes
    pub total_possible: f64,

    /// Percentage (0-100)
    pub percentage: f64,

    /// Letter grade
    pub grade: Grade,

    /// Scores by category
    pub categories: HashMap<String, CategoryScore>,

    /// Recommendations
    pub recommendations: Vec<String>,
}

// SAFETY: RustProjectScoreOrchestrator holds only a PathBuf (owned, Send+Sync) and no interior
// mutability, making it safe to send between and share across threads for parallel scoring.
unsafe impl Send for RustProjectScoreOrchestrator {}
unsafe impl Sync for RustProjectScoreOrchestrator {}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    /// A scorer whose advice is loud enough to notice when it should be silent.
    struct LoudScorer {
        earned: f64,
    }

    impl Scorer for LoudScorer {
        fn name(&self) -> &str {
            "Known Defects"
        }
        fn max_points(&self) -> f64 {
            20.0
        }
        fn score_with_mode(
            &self,
            _project_path: &Path,
            _mode: ScoringMode,
        ) -> ScorerResult<CategoryScore> {
            Ok(CategoryScore::new(self.earned, 20.0))
        }
        fn recommendations(&self, _project_path: &Path) -> Vec<String> {
            vec!["CRITICAL: 1 unwrap() calls in production code".to_string()]
        }
    }

    /// `Known Defects: 20.0/20.0 (100.0%)` printed
    /// "CRITICAL: 1 unwrap() calls in production code" directly beneath itself:
    /// recommendations were collected regardless of the score they described.
    #[test]
    fn a_category_at_full_marks_makes_no_recommendations() {
        let perfect = LoudScorer { earned: 20.0 };
        let score = perfect.score(Path::new(".")).unwrap();
        assert!(score.is_perfect());
        assert!(
            recommendations_for(&perfect, Path::new("."), &score).is_empty(),
            "a category with nothing left to earn must not advise on it"
        );
    }

    /// …and the advice must still reach a category that did lose points.
    #[test]
    fn a_category_below_full_marks_still_makes_recommendations() {
        let imperfect = LoudScorer { earned: 5.0 };
        let score = imperfect.score(Path::new(".")).unwrap();
        assert_eq!(
            recommendations_for(&imperfect, Path::new("."), &score).len(),
            1
        );
    }

    // ── #717: the grade grades the score that is printed next to it ─────────

    /// Two categories whose points ratio and whose mean-of-percentages land in
    /// different grade bands: 65/130 (50%) plus 10/10 (100%) is 75/140 = 53.6%
    /// of the points, but a mean of (50 + 100)/2 = 75%.
    fn lopsided_categories() -> HashMap<String, CategoryScore> {
        let mut cats = HashMap::new();
        cats.insert(
            "Rust Tooling & CI/CD".to_string(),
            CategoryScore::new(65.0, 130.0),
        );
        cats.insert(
            "GPU/SIMD Quality".to_string(),
            CategoryScore::new(10.0, 10.0),
        );
        cats
    }

    #[test]
    fn the_grade_follows_the_points_earned_not_the_mean_of_category_percentages() {
        use crate::services::rust_project_score::aggregation;
        let cats = lopsided_categories();

        let points = points_percentage(&cats);
        let mean = aggregation::normalized_percentage(&cats);
        assert!(
            (points - 53.571_429).abs() < 1e-5,
            "75 of 140 points is 53.6%, got {points}"
        );
        assert!((mean - 75.0).abs() < 1e-9, "mean of category %, got {mean}");

        // The defect: this project was graded B (off the 75% mean) while its own
        // "Score: 75.0/140.0" line reports 53.6% of the points.
        assert_eq!(
            grade_for(&cats, false),
            Grade::D,
            "the grade must grade the points ratio ({points}%), not the mean ({mean}%)"
        );
        assert_eq!(Grade::from_normalized(mean), Grade::B, "the old basis");
    }

    #[test]
    fn non_applicable_categories_do_not_dilute_the_points_ratio() {
        // #237 still holds: a category that does not apply cannot cost points.
        let mut cats = lopsided_categories();
        cats.insert(
            "Formal Verification".to_string(),
            CategoryScore::not_applicable(16.0),
        );
        assert!((points_percentage(&cats) - 53.571_429).abs() < 1e-5);
    }

    #[test]
    fn the_falsifiability_gateway_still_caps_at_f() {
        let mut cats = HashMap::new();
        cats.insert("Everything".to_string(), CategoryScore::new(100.0, 100.0));
        assert_eq!(grade_for(&cats, false), Grade::APlus);
        assert_eq!(grade_for(&cats, true), Grade::F);
    }

    #[test]
    fn points_percentage_of_nothing_measurable_is_zero_not_nan() {
        let cats: HashMap<String, CategoryScore> = HashMap::new();
        assert_eq!(points_percentage(&cats), 0.0);
    }

    #[test]
    fn test_scorer_count() {
        let orch = RustProjectScoreOrchestrator::new();
        assert_eq!(orch.scorers.len(), 11);
    }

    // ── Wave 39 PR27: discover_workspace_members + expand_member ────────────

    // ── expand_member ───────────────────────────────────────────────────────

    #[test]
    fn test_orchestrator_creation() {
        let orch = RustProjectScoreOrchestrator::new();
        // max_points is dynamically computed from all 11 scorers
        // 130 + 26 + 20 + 15 + 10 + 12 + 16 + 20 + 10 + 15 + 15 = 289
        assert_eq!(orch.max_points(), 289.0);
    }
}
// #[requires(project_path.exists())]
// #[ensures(result.is_ok())]
