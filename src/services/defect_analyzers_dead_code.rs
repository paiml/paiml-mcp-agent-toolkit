// DeadCodeDefectAnalyzer: constructors, trait impl, and helper methods for
// dead/unreachable code detection.

impl DeadCodeDefectAnalyzer {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for DeadCodeDefectAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl DefectAnalyzer for DeadCodeDefectAnalyzer {
    type Config = DeadCodeConfig;

    /// The analysis of `pmat analyze dead-code`. The one before got an empty graph and found nothing,
    /// in every project (GH-2720).
    async fn analyze(&self, project_path: &Path, _config: Self::Config) -> Result<Vec<Defect>> {
        use crate::cli::handlers::dead_code_handlers::run_dead_code_suite_within;

        let path = project_path.to_path_buf();
        let runtime = tokio::runtime::Handle::current();
        // It blocks its thread while `cargo check` runs, and the other checks share ours.
        let run =
            move || runtime.block_on(run_dead_code_suite_within(&path, false, DEAD_CODE_LIMIT));
        let found = tokio::task::spawn_blocking(run).await??;
        let items = found
            .report
            .files
            .iter()
            .flat_map(|f| f.items.iter().map(move |item| (f, item)));
        Ok(items
            .enumerate()
            .map(|(i, (file, item))| self.dead_code_item_to_defect(file, item, i + 1))
            .collect())
    }

    fn category(&self) -> DefectCategory {
        DefectCategory::DeadCode
    }

    fn supports_incremental(&self) -> bool {
        false // Requires full graph analysis
    }
}

/// Less than the 30 s that the report gives each check, so that `cargo check` is stopped and not left behind.
const DEAD_CODE_LIMIT: std::time::Duration = std::time::Duration::from_secs(25);

impl DeadCodeDefectAnalyzer {
    fn dead_code_item_to_defect(
        &self,
        file: &FileDeadCodeMetrics,
        item: &DeadCodeItem,
        index: usize,
    ) -> Defect {
        let kind = format!("{:?}", item.item_type).to_lowercase();
        Defect {
            id: format!("DEAD-{index:04}"),
            severity: match file.confidence {
                ConfidenceLevel::High => Severity::High,
                ConfidenceLevel::Medium => Severity::Medium,
                ConfidenceLevel::Low => Severity::Low,
            },
            category: DefectCategory::DeadCode,
            file_path: PathBuf::from(&file.path),
            line_start: item.line,
            line_end: None,
            column_start: None,
            column_end: None,
            message: format!("Dead {kind} '{}': {}", item.name, item.reason),
            rule_id: format!("dead-{kind}"),
            fix_suggestion: Some(format!("Remove unused {kind} '{}'", item.name)),
            metrics: HashMap::new(),
        }
    }
}
