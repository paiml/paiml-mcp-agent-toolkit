// Type definitions for refactor-auto setup and analysis
//
// Contains: configuration types, state, quality profiles, JSON response structs,
// analysis result types, refactoring request types, and GitHub integration types.
// Split from setup_analysis.rs for file health compliance (CB-040).

/// Configuration for refactor auto command
#[derive(Debug, Clone)]
pub struct RefactorAutoConfig {
    pub project_path: PathBuf,
    pub single_file_mode: bool,
    pub file: Option<PathBuf>,
    pub format: RefactorAutoOutputFormat,
    pub max_iterations: u32,
    pub cache_dir: Option<PathBuf>,
    pub dry_run: bool,
    pub ci_mode: bool,
    pub exclude_patterns: Vec<String>,
    pub include_patterns: Vec<String>,
    pub ignore_file: Option<PathBuf>,
    pub test_file: Option<PathBuf>,
    pub test_name: Option<String>,
    pub github_issue_url: Option<String>,
    pub bug_report_path: Option<PathBuf>,
}







// QualityMetrics, RefactorProgress, RefactorPhase moved to refactor_auto_types.rs


















