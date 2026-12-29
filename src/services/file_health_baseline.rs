/// Baseline file for ratchet mechanism
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHealthBaseline {
    pub version: String,
    pub generated: String,
    pub files: HashMap<String, BaselineEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Cache entry holding baseline data.
pub struct BaselineEntry {
    pub lines: usize,
    pub test_lines: usize,
    pub tlr: f32,
    pub health: u8,
    pub status: String,
}

impl FileHealthBaseline {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            version: "1.0".to_string(),
            generated: jiff::Timestamp::now().to_string(),
            files: HashMap::new(),
        }
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Add file.
    pub fn add_file(&mut self, metrics: &FileHealthMetrics) {
        let key = metrics.path.to_string_lossy().to_string();
        self.files.insert(
            key,
            BaselineEntry {
                lines: metrics.lines,
                test_lines: metrics.test_lines,
                tlr: metrics.tlr,
                health: metrics.health_score,
                status: metrics.size_class.as_str().to_string(),
            },
        );
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    /// Save data to the destination.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)
    }


}

impl Default for FileHealthBaseline {
    fn default() -> Self {
        Self::new()
    }
}

/// Scan a directory for source files and analyze health
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn scan_directory(root: &Path, extensions: &[&str], exclude_patterns: &[&str]) -> Vec<PathBuf> {
    let mut files = Vec::new();

    fn visit_dir(
        dir: &Path,
        root: &Path,
        extensions: &[&str],
        exclude_patterns: &[&str],
        files: &mut Vec<PathBuf>,
    ) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                // Match exclusions against the path relative to the scan root.
                // Using the absolute path here would false-positive when the
                // mount prefix itself contains a substring like `build/` or
                // `_generated` (observed in CI clean-room containers).
                let relative = path.strip_prefix(root).unwrap_or(&path);
                let rel_str = relative.to_string_lossy();

                let excluded = exclude_patterns.iter().any(|p| rel_str.contains(p));
                if excluded {
                    continue;
                }

                if path.is_dir() {
                    visit_dir(&path, root, extensions, exclude_patterns, files);
                } else if path.is_file() {
                    if let Some(ext) = path.extension() {
                        if extensions.iter().any(|e| ext == *e) {
                            files.push(path);
                        }
                    }
                }
            }
        }
    }

    visit_dir(root, root, extensions, exclude_patterns, &mut files);
    files
}

// ── Cross-Stack Health Types ───────────────────────────────────────────────

/// Stack-wide health report aggregating multiple projects
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackHealthReport {
    /// Per-project health reports
    pub projects: Vec<(String, FileHealthReport)>,
    /// Average health score across the stack
    pub stack_average_health: u8,
    /// Top-10 worst files across all projects
    pub stack_worst_files: Vec<(String, FileHealthMetrics)>,
    /// Overall stack grade
    pub stack_grade: HealthGrade,
}

impl StackHealthReport {
    /// Build a stack health report from individual project reports.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn from_projects(projects: Vec<(String, FileHealthReport)>) -> Self {
        let total_health: u64 = projects.iter().map(|(_, r)| r.average_health as u64).sum();
        let count = projects.len().max(1) as u64;
        let stack_average_health = (total_health / count) as u8;
        let stack_grade = HealthGrade::from_score(stack_average_health);

        // Collect all files across projects, sort by health ascending
        let mut all_files: Vec<(String, FileHealthMetrics)> = Vec::new();
        for (project_name, report) in &projects {
            for file in &report.critical_files {
                all_files.push((project_name.clone(), file.clone()));
            }
            for file in &report.problem_files {
                all_files.push((project_name.clone(), file.clone()));
            }
        }
        all_files.sort_by_key(|(_, f)| f.health_score);
        let stack_worst_files: Vec<_> = all_files.into_iter().take(10).collect();

        Self {
            projects,
            stack_average_health,
            stack_worst_files,
            stack_grade,
        }
    }
}

/// Default exclusion patterns for Rust projects
pub const DEFAULT_EXCLUDE_PATTERNS: &[&str] = &[
    "target/",
    ".git/",
    "node_modules/",
    "vendor/",
    ".pmat-cache/",
    "_generated",
    ".generated.",
    "generated_contracts.rs", // pv codegen output — build artifact
    ".lake/",  // Lean 4 package cache (submodule dependencies)
    ".elan/",  // Lean toolchain
    "generated/", // Code generated by pv scaffold
    "build/",  // Common build output
];

/// Default extensions for Rust projects
pub const RUST_EXTENSIONS: &[&str] = &["rs"];


#[cfg(test)]
impl FileHealthBaseline {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    /// Load data from the source.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let content = fs::read_to_string(path)?;
        serde_json::from_str(&content)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

