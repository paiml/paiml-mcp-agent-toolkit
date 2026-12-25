// Method implementations for hooks_config types.
// Included from hooks_config.rs — no `use` imports or inner attributes allowed.

impl TdgHooksConfig {
    /// Load configuration from .pmat/tdg-rules.toml
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn load(project_root: &Path) -> Result<Self> {
        let config_path = project_root.join(".pmat").join("tdg-rules.toml");

        if !config_path.exists() {
            // Return default config if file doesn't exist
            return Ok(Self::default());
        }

        let contents = fs::read_to_string(&config_path)
            .context(format!("Failed to read config file: {:?}", config_path))?;

        let config: TdgHooksConfig = toml::from_str(&contents)
            .context(format!("Failed to parse config file: {:?}", config_path))?;
        let unused = unused_settings(&toml::from_str(&contents)?);
        anyhow::ensure!(
            unused.is_empty(),
            "{} has settings that pmat does not use: {}. Please remove them",
            config_path.display(),
            unused.join(", ")
        );

        Ok(config)
    }

    /// Create default configuration file at .pmat/tdg-rules.toml
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn create_default(project_root: &Path) -> Result<()> {
        // Create .pmat directory if it doesn't exist, with its own ignore rule
        // (#1070); the config write below reports if it could not be made.
        let pmat_dir = crate::utils::pmat_cache_dir::ensure_cache_dir(project_root);
        let config_path = pmat_dir.join("tdg-rules.toml");

        // Don't overwrite existing config
        if config_path.exists() {
            return Ok(());
        }

        let default_config = Self::default();
        let toml_string = toml::to_string_pretty(&default_config)
            .context("Failed to serialize default config")?;

        fs::write(&config_path, toml_string)
            .context(format!("Failed to write config file: {:?}", config_path))?;

        Ok(())
    }
}

/// The sections of the file with the settings that have an effect
const SETTINGS: [(&str, &[&str]); 2] = [
    (
        "quality_gates",
        &[
            "min_grades",
            "rust_min_grade",
            "typescript_min_grade",
            "python_min_grade",
            "max_score_drop",
            "allow_grade_drop",
            "mode",
            "block_on_regression",
            "block_on_new_files_below_threshold",
        ],
    ),
    (
        "baseline",
        &["auto_update_on_commit", "baseline_path", "store_in_git"],
    ),
];

/// The sections and settings of `file` that are not in [`SETTINGS`]
fn unused_settings(file: &toml::Table) -> Vec<String> {
    let mut unused = Vec::new();
    for (section, settings) in file {
        let known = SETTINGS.iter().find(|(name, _)| name == section);
        match (known, settings.as_table()) {
            (Some((_, known)), Some(settings)) => {
                let names = settings.keys().filter(|s| !known.contains(&s.as_str()));
                unused.extend(names.map(|name| format!("{section}.{name}")));
            }
            _ => unused.push(section.clone()),
        }
    }
    unused
}

impl QualityGatesConfig {
    /// These grades as the value of `tdg check-quality --min-grade`
    pub(crate) fn min_grade_option(&self) -> String {
        let mut languages: Vec<&str> = self.min_grades.keys().map(String::as_str).collect();
        languages.extend(["rust", "typescript", "javascript", "python"]);
        languages.sort_unstable();
        languages.dedup();
        let mut option = self.get_default_min_grade().to_string();
        for language in languages {
            if let Some(grade) = self.get_min_grade(language) {
                option.push_str(&format!(",{language}={grade}"));
            }
        }
        option
    }

    /// Get minimum grade for a language (with fallback to deprecated fields)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn get_min_grade(&self, language: &str) -> Option<&str> {
        // Try new min_grades map first
        if let Some(grade) = self.min_grades.get(language) {
            return Some(grade.as_str());
        }

        // Fallback to deprecated fields for backward compatibility
        match language.to_lowercase().as_str() {
            "rust" => self.rust_min_grade.as_deref(),
            "typescript" | "javascript" => self.typescript_min_grade.as_deref(),
            "python" => self.python_min_grade.as_deref(),
            _ => None,
        }
    }

    /// Get default minimum grade (B+ for most languages)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn get_default_min_grade(&self) -> &str {
        "B+"
    }
}

impl std::fmt::Display for EnforcementMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Strict => write!(f, "strict"),
            Self::Warning => write!(f, "warning"),
            Self::Disabled => write!(f, "disabled"),
        }
    }
}
