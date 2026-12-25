// Core orchestration: constructor, report generation, analyzer dispatch, summary computation

impl DefectReportService {
    /// Create a new defect report service
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        let cpus = crate::utils::parallelism::logical_parallelism();
        Self {
            semaphore: Arc::new(Semaphore::new(cpus * 2)),
        }
    }

    /// Generate a comprehensive defect report
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn generate_report(&self, project_path: &Path) -> Result<DefectReport> {
        self.generate_report_of(project_path, &[], 50).await
    }

    /// Generate a report of some analyses (none named: all of them), without the findings whose
    /// confidence, from 0 to 100, is under `min_confidence`. Only performance findings have one.
    pub async fn generate_report_of(
        &self,
        project_path: &Path,
        analyses: &[AnalysisType],
        min_confidence: u8,
    ) -> Result<DefectReport> {
        let start_time = std::time::Instant::now();
        info!(
            "Starting comprehensive defect analysis for: {}",
            project_path.display()
        );

        // Collect defects from all analyzers in parallel
        let (mut defects, not_checked) = self.collect_all_defects(project_path, analyses).await;
        let confident = |c: &f64| *c >= f64::from(min_confidence);
        defects.retain(|d| d.metrics.get("confidence").is_none_or(confident));
        let project = crate::services::project_analyzer::Project::new(project_path)?;

        // Build file index
        let mut file_index = BTreeMap::new();
        for defect in &defects {
            file_index
                .entry(defect.file_path.clone())
                .or_insert_with(Vec::new)
                .push(defect.id.clone());
        }

        // Compute summary statistics
        let summary = self.compute_summary(&defects);

        // Generate report
        let report = DefectReport {
            metadata: ReportMetadata {
                tool: "pmat".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                generated_at: Utc::now(),
                project_root: project_path.to_path_buf(),
                total_files_analyzed: project.source_files().len(),
                analysis_duration_ms: start_time.elapsed().as_millis() as u64,
                not_checked,
            },
            defects,
            summary,
            file_index,
        };

        info!(
            "Defect analysis completed: {} defects found in {} files",
            report.defects.len(),
            report.file_index.len()
        );

        Ok(report)
    }

    /// The findings of the wanted checks, and the checks that have no result, with the reason. A check
    /// that was stopped or failed must not look like one that found nothing (GH-2720).
    async fn collect_all_defects(
        &self,
        path: &Path,
        analyses: &[AnalysisType],
    ) -> (Vec<Defect>, BTreeMap<String, String>) {
        use AnalysisType as A;
        let all = analyses.is_empty() || analyses.contains(&A::All);
        let wanted = |analysis| all || analyses.contains(&analysis);
        let limit = &self.semaphore;
        let complexity = self.analyze_complexity_defects(path, limit);
        let debt = self.analyze_satd_defects(path, limit);
        let dead_code = self.analyze_dead_code_defects(path, limit);
        let duplication = self.analyze_duplication_defects(path, limit);
        let performance = self.analyze_performance_defects(path, limit);
        let (complexity, debt, dead_code, duplication, performance) = tokio::join!(
            run_check(wanted(A::Complexity), complexity),
            run_check(wanted(A::TechnicalDebt), debt),
            run_check(wanted(A::DeadCode), dead_code),
            run_check(wanted(A::Duplication), duplication),
            run_check(wanted(A::BigO), performance),
        );

        let mut defects = Vec::new();
        let mut not_checked = BTreeMap::new();
        for (name, result) in [
            (A::Complexity, complexity),
            (A::TechnicalDebt, debt),
            (A::DeadCode, dead_code),
            (A::Duplication, duplication),
            (A::BigO, performance),
        ] {
            match result {
                Ok(found) => defects.extend(found),
                Err(reason) => {
                    warn!("{name}: {reason}");
                    not_checked.insert(name.to_string(), reason);
                }
            }
        }
        if all {
            let reason = "this report does not look for circular dependencies";
            not_checked.insert("architecture".to_string(), reason.to_string());
        }

        // Sort by severity, then file, then line
        defects.sort_by_key(|d| (d.severity, d.file_path.clone(), d.line_start));
        (defects, not_checked)
    }

    /// Analyze complexity defects
    async fn analyze_complexity_defects(
        &self,
        project_path: &Path,
        semaphore: &Arc<Semaphore>,
    ) -> Result<Vec<Defect>> {
        let _permit = semaphore.acquire().await?;
        debug!("Analyzing complexity defects");

        use crate::services::defect_analyzers::{ComplexityConfig, ComplexityDefectAnalyzer};

        let analyzer = ComplexityDefectAnalyzer;
        let config = ComplexityConfig::default();

        analyzer.analyze(project_path, config).await
    }

    /// Analyze SATD defects
    async fn analyze_satd_defects(
        &self,
        project_path: &Path,
        semaphore: &Arc<Semaphore>,
    ) -> Result<Vec<Defect>> {
        let _permit = semaphore.acquire().await?;
        debug!("Analyzing SATD defects");

        use crate::services::defect_analyzers::{SATDConfig, SATDDefectAnalyzer};

        let analyzer = SATDDefectAnalyzer::new();
        let config = SATDConfig::default();

        analyzer.analyze(project_path, config).await
    }

    /// Analyze dead code defects
    async fn analyze_dead_code_defects(
        &self,
        project_path: &Path,
        semaphore: &Arc<Semaphore>,
    ) -> Result<Vec<Defect>> {
        let _permit = semaphore.acquire().await?;
        debug!("Analyzing dead code defects");

        use crate::services::defect_analyzers::{DeadCodeConfig, DeadCodeDefectAnalyzer};

        let analyzer = DeadCodeDefectAnalyzer::new();
        let config = DeadCodeConfig::default();

        analyzer.analyze(project_path, config).await
    }

    /// Analyze duplication defects
    async fn analyze_duplication_defects(
        &self,
        project_path: &Path,
        semaphore: &Arc<Semaphore>,
    ) -> Result<Vec<Defect>> {
        let _permit = semaphore.acquire().await?;
        debug!("Analyzing duplication defects");

        use crate::services::defect_analyzers::{DuplicationConfig, DuplicationDefectAnalyzer};

        let analyzer = DuplicationDefectAnalyzer::new();
        let config = DuplicationConfig::default();

        analyzer.analyze(project_path, config).await
    }

    /// Analyze performance defects
    async fn analyze_performance_defects(
        &self,
        project_path: &Path,
        semaphore: &Arc<Semaphore>,
    ) -> Result<Vec<Defect>> {
        let _permit = semaphore.acquire().await?;
        debug!("Analyzing performance defects");

        use crate::services::defect_analyzers::{PerformanceConfig, PerformanceDefectAnalyzer};

        let analyzer = PerformanceDefectAnalyzer::new();
        let config = PerformanceConfig::default();

        analyzer.analyze(project_path, config).await
    }

    /// Compute summary statistics
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "score_range")]
    pub fn compute_summary(&self, defects: &[Defect]) -> DefectSummary {
        let mut by_severity = BTreeMap::new();
        let mut by_category = BTreeMap::new();
        let mut file_defect_counts: HashMap<PathBuf, (usize, f64)> = HashMap::new();

        for defect in defects {
            // Count by severity
            *by_severity
                .entry(format!("{:?}", defect.severity).to_lowercase())
                .or_insert(0) += 1;

            // Count by category
            *by_category
                .entry(format!("{:?}", defect.category))
                .or_insert(0) += 1;

            // Track file defect counts and scores
            let (count, score) = file_defect_counts
                .entry(defect.file_path.clone())
                .or_insert((0, 0.0));
            *count += 1;
            *score += defect.severity_weight();
        }

        // Find hotspot files
        let mut hotspots: Vec<_> = file_defect_counts
            .into_iter()
            .map(|(path, (count, score))| FileHotspot {
                path,
                defect_count: count,
                severity_score: score,
            })
            .collect();

        // Sort by severity score descending
        hotspots.sort_by(|a, b| {
            b.severity_score
                .partial_cmp(&a.severity_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Keep top 10 hotspots
        hotspots.truncate(10);

        DefectSummary {
            total_defects: defects.len(),
            by_severity,
            by_category,
            hotspot_files: hotspots,
        }
    }
}

/// Run a wanted check for at most [`CHECK_LIMIT`]. The error is the reason why it has no result.
async fn run_check(
    wanted: bool,
    check: impl std::future::Future<Output = Result<Vec<Defect>>>,
) -> Result<Vec<Defect>, String> {
    if !wanted {
        return Ok(Vec::new());
    }
    match tokio::time::timeout(CHECK_LIMIT, check).await {
        Ok(found) => found.map_err(|e| format!("failed: {e:#}")),
        Err(_) => Err(format!("not finished after {} s", CHECK_LIMIT.as_secs())),
    }
}

const CHECK_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

impl Default for DefectReportService {
    fn default() -> Self {
        Self::new()
    }
}
