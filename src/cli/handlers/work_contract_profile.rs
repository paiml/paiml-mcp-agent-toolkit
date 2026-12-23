// Contract Profiles: opt-in tiers for Design by Contract
// Spec: docs/specifications/dbc.md §2

/// Contract profile — determines which claims are generated and enforced
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ContractProfile {
    /// Any project with git + build/test. 6 claims.
    Universal,
    /// Cargo project (Cargo.toml). 14 claims.
    Rust,
    /// Full batuta stack (.pmat/ dir). 25 claims.
    Pmat,
    /// Third-party stack manifest. Variable claims.
    Stack { manifest_path: PathBuf },
    /// User-defined cherry-picked claims.
    Custom { claim_ids: Vec<String> },
}

impl ContractProfile {
    /// Auto-detect profile from project structure.
    /// Evaluated top-down, first match wins.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn detect(project_path: &Path) -> Self {
        // Check for explicit config override first
        let config_path = project_path.join(".pmat-work").join("config.toml");
        if config_path.exists() {
            if let Ok(config) = DbcConfig::load_from_path(&config_path) {
                if let Some(profile) = config.profile_override {
                    return profile;
                }
            }
        }

        // Check for stack manifest
        let stack_path = project_path.join(".dbc-stack.toml");
        if stack_path.exists() {
            return ContractProfile::Stack {
                manifest_path: stack_path,
            };
        }

        // Check for pmat index (full batuta stack)
        let pmat_db = project_path.join(".pmat").join("context.db");
        let pmat_idx = project_path.join(".pmat").join("context.idx");
        if pmat_db.exists() || pmat_idx.exists() {
            return ContractProfile::Pmat;
        }

        // Check for Cargo.toml (Rust project)
        if project_path.join("Cargo.toml").exists() {
            return ContractProfile::Rust;
        }

        // Check for git (universal)
        if project_path.join(".git").exists() {
            return ContractProfile::Universal;
        }

        // Fallback to universal (we'll verify git later in toolchain check)
        ContractProfile::Universal
    }

    /// Human-readable profile name
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn name(&self) -> &str {
        match self {
            ContractProfile::Universal => "Universal",
            ContractProfile::Rust => "Rust",
            ContractProfile::Pmat => "Pmat",
            ContractProfile::Stack { .. } => "Stack",
            ContractProfile::Custom { .. } => "Custom",
        }
    }

    /// Required tools for this profile
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn required_tools(&self) -> Vec<RequiredTool> {
        match self {
            ContractProfile::Universal => vec![RequiredTool {
                name: "git".to_string(),
                claim_id: "require.compiles".to_string(),
                install_hint: "Install git from https://git-scm.com".to_string(),
            }],
            ContractProfile::Rust => vec![
                RequiredTool {
                    name: "cargo".to_string(),
                    claim_id: "require.compiles".to_string(),
                    install_hint: "Install Rust from https://rustup.rs".to_string(),
                },
                RequiredTool {
                    name: "cargo-clippy".to_string(),
                    claim_id: "invariant.lint".to_string(),
                    install_hint: "rustup component add clippy".to_string(),
                },
                RequiredTool {
                    name: "cargo-llvm-cov".to_string(),
                    claim_id: "ensure.coverage".to_string(),
                    install_hint: "cargo +nightly install cargo-llvm-cov".to_string(),
                },
                RequiredTool {
                    name: "cargo-audit".to_string(),
                    claim_id: "ensure.supply_chain".to_string(),
                    install_hint: "cargo install cargo-audit".to_string(),
                },
            ],
            ContractProfile::Pmat => vec![
                RequiredTool {
                    name: "cargo".to_string(),
                    claim_id: "require.compiles".to_string(),
                    install_hint: "Install Rust from https://rustup.rs".to_string(),
                },
                RequiredTool {
                    name: "cargo-clippy".to_string(),
                    claim_id: "invariant.lint".to_string(),
                    install_hint: "rustup component add clippy".to_string(),
                },
                RequiredTool {
                    name: "cargo-llvm-cov".to_string(),
                    claim_id: "ensure.coverage".to_string(),
                    install_hint: "cargo +nightly install cargo-llvm-cov".to_string(),
                },
                RequiredTool {
                    name: "cargo-audit".to_string(),
                    claim_id: "ensure.supply_chain".to_string(),
                    install_hint: "cargo install cargo-audit".to_string(),
                },
                RequiredTool {
                    name: "pmat".to_string(),
                    claim_id: "invariant.satd".to_string(),
                    install_hint: "cargo install pmat".to_string(),
                },
            ],
            ContractProfile::Stack { .. } | ContractProfile::Custom { .. } => {
                // Stack/Custom tools are checked separately via manifest
                vec![]
            }
        }
    }
}

/// A tool required by a contract profile
#[derive(Debug, Clone)]
pub struct RequiredTool {
    /// Tool binary name (looked up in PATH)
    pub name: String,
    /// Which claim needs this tool
    pub claim_id: String,
    /// How to install the tool
    pub install_hint: String,
}

impl RequiredTool {
    /// Check if this tool is available on the system
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn is_available(&self) -> bool {
        which_tool(&self.name)
    }
}

/// A tool that was required but not found
#[derive(Debug, Clone)]
pub struct MissingTool {
    /// Tool name
    pub name: String,
    /// Claim that needs it
    pub claim_id: String,
    /// Install instructions
    pub install_hint: String,
}

/// Check if a tool binary exists in PATH
fn which_tool(name: &str) -> bool {
    // Handle special cases
    let mut cmd = match name {
        "cargo-clippy" | "cargo-llvm-cov" | "cargo-audit" => {
            let mut c = std::process::Command::new("cargo");
            c.args([name.trim_start_matches("cargo-"), "--version"]);
            c
        }
        _ => {
            let mut c = std::process::Command::new("which");
            c.arg(name);
            c
        }
    };
    probe_succeeds(&mut cmd)
}

/// #1472: run a tool probe with no stdin, so a non-interactive shell can never
/// leave `work start` blocked on an inherited descriptor.
fn probe_succeeds(cmd: &mut std::process::Command) -> bool {
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Check toolchain requirements for a profile. Returns list of missing tools.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn check_toolchain(profile: &ContractProfile, _project_path: &Path) -> Vec<MissingTool> {
    profile
        .required_tools()
        .into_iter()
        .filter(|tool| !tool.is_available())
        .map(|tool| MissingTool {
            name: tool.name,
            claim_id: tool.claim_id,
            install_hint: tool.install_hint,
        })
        .collect()
}

/// §2.4: fail at once when a tool for a claim of the profile is missing.
fn require_tools(profile: &ContractProfile, project_path: &Path, without: &[String]) -> Result<()> {
    let mut missing = check_toolchain(profile, project_path);
    missing.retain(|tool| !without.contains(&tool.claim_id));
    if missing.is_empty() {
        return Ok(());
    }
    let names: Vec<_> = missing.iter().map(|tool| tool.name.as_str()).collect();
    let claims: Vec<_> = missing.iter().map(|tool| tool.claim_id.as_str()).collect();
    anyhow::bail!(
        "Toolchain precondition failure for {} profile: {} missing tool(s): {}\n\
         Options:\n\
         1. Install missing tools\n\
         2. Downgrade: pmat work start <id> --profile universal\n\
         3. Exclude: pmat work start <id> --without {}",
        profile.name(),
        missing.len(),
        names.join(", "),
        claims.join(","),
    );
}

/// DbC configuration from .pmat-work/config.toml
#[derive(Debug, Clone, Default)]
pub struct DbcConfig {
    /// Override the auto-detected profile
    pub profile_override: Option<ContractProfile>,
    /// Custom threshold overrides
    pub thresholds: DbcThresholdOverrides,
    /// Whether rescue protocol is enabled
    pub rescue_enabled: Option<bool>,
    /// Checkpoint configuration
    pub pre_commit_hook: bool,
}

/// Threshold overrides from config
#[derive(Debug, Clone, Default)]
pub struct DbcThresholdOverrides {
    pub coverage_pct: Option<f64>,
    pub max_complexity: Option<u32>,
    pub max_file_lines: Option<usize>,
}

impl DbcConfig {
    /// Load DbC config from .pmat-work/config.toml
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn load(project_path: &Path) -> Self {
        let config_path = project_path.join(".pmat-work").join("config.toml");
        Self::load_from_path(&config_path).unwrap_or_default()
    }

    /// Load from a specific path
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn load_from_path(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read config: {}", path.display()))?;
        Self::parse_toml(&content)
    }

    /// Parse TOML content into DbcConfig
    fn parse_toml(content: &str) -> Result<Self> {
        let table: toml::Table = content.parse().context("Failed to parse config.toml")?;

        let mut config = DbcConfig::default();

        if let Some(dbc) = table.get("dbc").and_then(|v| v.as_table()) {
            // Profile override
            if let Some(profile_str) = dbc.get("profile").and_then(|v| v.as_str()) {
                config.profile_override = match profile_str {
                    "universal" => Some(ContractProfile::Universal),
                    "rust" => Some(ContractProfile::Rust),
                    "pmat" => Some(ContractProfile::Pmat),
                    "custom" => {
                        let claims = dbc
                            .get("claims")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default();
                        Some(ContractProfile::Custom { claim_ids: claims })
                    }
                    other => anyhow::bail!(
                        "[dbc] profile = \"{other}\" is no profile; there is universal, rust, pmat and custom"
                    ),
                };
            }

            // Threshold overrides
            if let Some(thresholds) = dbc.get("thresholds").and_then(|v| v.as_table()) {
                config.thresholds = DbcThresholdOverrides {
                    coverage_pct: configured_limit(thresholds, "coverage_pct")?,
                    max_complexity: configured_limit(thresholds, "max_complexity")?.map(|n| n as u32),
                    max_file_lines: configured_limit(thresholds, "max_file_lines")?.map(|n| n as usize),
                };
            }

            // Rescue config
            if let Some(rescue) = dbc.get("rescue").and_then(|v| v.as_table()) {
                if let Some(enabled) = rescue.get("enabled").and_then(|v| v.as_bool()) {
                    config.rescue_enabled = Some(enabled);
                }
            }

            // Checkpoint config
            if let Some(checkpoints) = dbc.get("checkpoints").and_then(|v| v.as_table()) {
                if let Some(hook) = checkpoints.get("pre_commit_hook").and_then(|v| v.as_bool()) {
                    config.pre_commit_hook = hook;
                }
            }
        }

        Ok(config)
    }
}

/// A limit of `[dbc.thresholds]`. One that is no number was skipped without a word.
fn configured_limit(thresholds: &toml::Table, name: &str) -> Result<Option<f64>> {
    let Some(value) = thresholds.get(name) else {
        return Ok(None);
    };
    match value.as_float().or(value.as_integer().map(|n| n as f64)) {
        Some(limit) if limit >= 0.0 => Ok(Some(limit)),
        _ => anyhow::bail!("[dbc.thresholds] {name} = {value} is not a limit"),
    }
}

impl DbcConfig {
    /// The limits that `work complete` tests: the defaults, and those of `[dbc.thresholds]`,
    /// which stood in the contract's clauses only.
    fn tested_limits(&self) -> ContractThresholds {
        let defaults = ContractThresholds::default();
        let own = &self.thresholds;
        ContractThresholds {
            min_coverage_pct: own.coverage_pct.unwrap_or(defaults.min_coverage_pct),
            max_function_complexity: own.max_complexity.unwrap_or(defaults.max_function_complexity),
            max_file_lines: own.max_file_lines.unwrap_or(defaults.max_file_lines),
            ..defaults
        }
    }
}

/// Generate claims for a given profile
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn claims_for_profile(profile: &ContractProfile, config: &DbcConfig) -> Vec<ContractClause> {
    let max_complexity = config.thresholds.max_complexity.unwrap_or(20) as f64;
    let max_file_lines = config.thresholds.max_file_lines.unwrap_or(500) as f64;
    let coverage_pct = config.thresholds.coverage_pct.unwrap_or(95.0);

    match profile {
        ContractProfile::Universal => universal_claims(max_file_lines),
        ContractProfile::Rust => rust_claims(max_complexity, max_file_lines, coverage_pct),
        ContractProfile::Pmat => pmat_claims(max_complexity, max_file_lines, coverage_pct),
        ContractProfile::Custom { claim_ids } => {
            // Generate all Pmat claims, then filter to requested IDs
            let all = pmat_claims(max_complexity, max_file_lines, coverage_pct);
            all.into_iter()
                .filter(|c| claim_ids.contains(&c.id))
                .collect()
        }
        ContractProfile::Stack { manifest_path } => {
            // §2.6: Load manifest, resolve extends field, merge base + stack claims
            match std::fs::read_to_string(manifest_path) {
                Ok(content) => match StackManifest::parse(&content) {
                    Ok(manifest) => manifest.resolve_base_claims(config),
                    Err(_) => universal_claims(max_file_lines),
                },
                Err(_) => universal_claims(max_file_lines),
            }
        }
    }
}

/// Classify a flat list of clauses into the Meyer triad
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn classify_claims(
    clauses: &[ContractClause],
) -> (
    Vec<ContractClause>,
    Vec<ContractClause>,
    Vec<ContractClause>,
) {
    let mut require = Vec::new();
    let mut ensure = Vec::new();
    let mut invariant = Vec::new();

    for clause in clauses {
        match clause.kind {
            ClauseKind::Require => require.push(clause.clone()),
            ClauseKind::Ensure => ensure.push(clause.clone()),
            ClauseKind::Invariant => invariant.push(clause.clone()),
        }
    }

    (require, ensure, invariant)
}

/// `--without` takes the id of a claim, or the part of it after the point: `coverage` for
/// `ensure.coverage`.
fn names_claim(name: &str, id: &str) -> bool {
    id == name || id.split_once('.').is_some_and(|(_, short)| short == name)
}

/// Apply explicit exclusions (--without). Returns (active, excluded).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn apply_exclusions(
    clauses: Vec<ContractClause>,
    without: &[String],
) -> (Vec<ContractClause>, Vec<ExcludedClaim>) {
    let left_out = |id: &str| without.iter().any(|name| names_claim(name, id));
    let (excluded_clauses, active): (Vec<_>, Vec<_>) =
        clauses.into_iter().partition(|c| left_out(&c.id));

    let excluded = excluded_clauses
        .into_iter()
        .map(|c| ExcludedClaim {
            flag: format!("--without {}", c.id),
            id: c.id,
            reason: "developer_excluded".to_string(),
        })
        .collect();

    (active, excluded)
}

/// Refuse a `--without` name that no claim has: it used to be accepted and left nothing out.
pub(crate) fn check_excluded_ids(project_path: &Path, without: &[String]) -> Result<()> {
    let config = DbcConfig::load(project_path);
    let detected = claims_for_profile(&ContractProfile::detect(project_path), &config);
    let mut known = claims_for_profile(&ContractProfile::Pmat, &config);
    known.extend(detected);
    let mut known: Vec<&str> = known.iter().map(|clause| clause.id.as_str()).collect();
    known.sort_unstable();
    known.dedup();
    let is_known = |name: &str| known.iter().any(|id| names_claim(name, id));
    let unknown = without.iter().find(|name| !is_known(name));
    if let Some(id) = unknown {
        anyhow::bail!("--without {id}: there is no such claim. Known: {}", known.join(", "));
    }
    Ok(())
}

/// Refuse settings that pmat cannot use: a broken `.pmat-work/config.toml` or `.dbc-stack.toml`
/// was replaced by the defaults, and the claims of a good manifest were counted as "checked at
/// completion", although nothing runs their commands.
pub(crate) fn check_contract_settings(project_path: &Path, without: &[String]) -> Result<()> {
    let config = project_path.join(".pmat-work").join("config.toml");
    if config.exists() {
        DbcConfig::load_from_path(&config)
            .with_context(|| format!("cannot use {}", config.display()))
            .map_err(crate::cli_exit::configuration_error)?;
    }
    let ContractProfile::Stack { manifest_path } = ContractProfile::detect(project_path) else {
        return Ok(());
    };
    let read = std::fs::read_to_string(&manifest_path).map_err(anyhow::Error::from);
    let manifest = read
        .and_then(|content| StackManifest::parse(&content))
        .with_context(|| format!("cannot use {}", manifest_path.display()))
        .map_err(crate::cli_exit::configuration_error)?;
    let base = manifest.extends.as_deref().unwrap_or("universal");
    if !matches!(base, "universal" | "rust" | "pmat") {
        return Err(crate::cli_exit::configuration_error(anyhow::anyhow!(
            "{}: extends = \"{base}\" is no profile; there is universal, rust and pmat",
            manifest_path.display()
        )));
    }
    let clauses = manifest.to_contract_clauses();
    let left_out = |id: &str| without.iter().any(|name| names_claim(name, id));
    let Some(clause) = clauses.iter().find(|clause| !left_out(&clause.id)) else {
        return Ok(());
    };
    Err(crate::cli_exit::with_code(
        crate::cli_exit::ExitCode::MisuseError,
        anyhow::anyhow!(
            "pmat does not run the commands of .dbc-stack.toml yet, so nothing would test the \
             claim `{0}`. Leave it out with `--without {0}`, or choose a profile with `--profile`",
            clause.id
        ),
    ))
}

/// The default claims without those the user left out: with `--without`, or by choosing a
/// profile that does not have them. A claim stays as long as one clause still asks for it.
fn chosen_claims(config: &DbcConfig, without: &[String]) -> (Vec<FalsifiableClaim>, Vec<ExcludedClaim>) {
    let all = claims_for_profile(&ContractProfile::Pmat, config);
    let profile = config.profile_override.as_ref();
    let chosen = claims_for_profile(profile.unwrap_or(&ContractProfile::Pmat), config);
    let (active, excluded) = apply_exclusions(chosen, without);

    let mut claims = WorkContract::default_claims();
    claims.retain(|claim| {
        let asks = |clause: &ContractClause| clause.falsification_method == claim.falsification_method;
        active.iter().any(asks) || !all.iter().any(asks)
    });
    name_limits(&mut claims, &config.tested_limits());
    (claims, excluded)
}

/// Let the claims name the limits that are tested, and not the defaults.
fn name_limits(claims: &mut [FalsifiableClaim], limits: &ContractThresholds) {
    for claim in claims {
        let (hypothesis, limit) = match claim.falsification_method {
            FalsificationMethod::AbsoluteCoverage => {
                let limit = limits.min_coverage_pct;
                (format!("Total coverage >= {limit}%"), limit)
            }
            FalsificationMethod::ComplexityRegression => {
                let limit = limits.max_function_complexity;
                (format!("No function exceeds complexity {limit}"), f64::from(limit))
            }
            FalsificationMethod::FileSizeRegression => {
                let limit = limits.max_file_lines;
                (format!("No file exceeds {limit} lines"), limit as f64)
            }
            _ => continue,
        };
        claim.hypothesis = hypothesis;
        claim.evidence_required = EvidenceType::NumericComparison {
            actual: 0.0,
            threshold: limit,
        };
    }
}

#[cfg(test)]
mod chosen_claims_tests {
    use super::*;

    fn methods(profile: Option<ContractProfile>, without: &[&str]) -> Vec<FalsificationMethod> {
        let config = DbcConfig {
            profile_override: profile,
            ..DbcConfig::default()
        };
        let without: Vec<String> = without.iter().map(ToString::to_string).collect();
        let (claims, excluded) = chosen_claims(&config, &without);
        assert_eq!(excluded.len(), without.len());
        claims.into_iter().map(|claim| claim.falsification_method).collect()
    }

    #[test]
    fn a_claim_that_was_left_out_is_not_tested() {
        use FalsificationMethod::{AbsoluteCoverage, ManifestIntegrity};
        let all = methods(None, &[]);
        assert_eq!(all.len(), WorkContract::default_claims().len());

        let rest = methods(None, &["ensure.coverage", "invariant.compiles"]);
        assert!(!rest.contains(&AbsoluteCoverage));
        assert!(rest.contains(&ManifestIntegrity), "other clauses still ask for it");
        assert_eq!(rest.len(), all.len() - 1);
        assert_eq!(methods(None, &["coverage", "ensure.tests_pass"]), rest);
    }

    /// `work start` showed "No file exceeds 300 lines", and `work complete` tested 500.
    #[test]
    fn the_configured_limits_are_the_ones_tested() {
        let project = tempfile::tempdir().expect("tempdir");
        let settings = project.path().join(".pmat-work");
        std::fs::create_dir(&settings).expect("mkdir");
        let text = "[dbc]\nprofile = \"universal\"\n[dbc.thresholds]\ncoverage_pct = 80\n\
                    max_complexity = 10\nmax_file_lines = 300\n";
        std::fs::write(settings.join("config.toml"), text).expect("write");

        let start = |id: &str| WorkContract::with_dbc(id.into(), "abc".into(), project.path(), &[], 1);
        let mut flat = WorkContract::new("T-2".into(), "abc".into());
        flat.leave_out(project.path(), &[]);
        for contract in [start("T-1").expect("contract"), flat] {
            let tested = &contract.thresholds;
            assert_eq!(tested.min_coverage_pct, 80.0);
            assert_eq!(tested.max_function_complexity, 10);
            assert_eq!(tested.max_file_lines, 300);
            let file_size = "No file exceeds 300 lines";
            assert!(contract.claims.iter().any(|claim| claim.hypothesis == file_size));
        }

        let config = DbcConfig::load(project.path());
        let (mut claims, defaults) = (WorkContract::default_claims(), WorkContract::default_claims());
        name_limits(&mut claims, &ContractThresholds::default());
        let texts = |claims: &[FalsifiableClaim]| -> Vec<String> {
            claims.iter().map(|claim| claim.hypothesis.clone()).collect()
        };
        assert_eq!(texts(&claims), texts(&defaults));
        name_limits(&mut claims, &config.tested_limits());
        let texts = texts(&claims);
        assert!(texts.contains(&"Total coverage >= 80%".to_string()), "{texts:?}");
        assert!(texts.contains(&"No function exceeds complexity 10".to_string()), "{texts:?}");
    }

    #[test]
    fn a_smaller_profile_has_fewer_claims() {
        use FalsificationMethod::{AbsoluteCoverage, BookValidation, GitHubSync, RegressionGate};
        let universal = methods(Some(ContractProfile::Universal), &[]);
        assert!(universal.contains(&GitHubSync));
        assert!(universal.contains(&RegressionGate), "has its own switch");
        assert!(!universal.contains(&AbsoluteCoverage));
        let rust = methods(Some(ContractProfile::Rust), &[]);
        assert!(rust.contains(&AbsoluteCoverage) && !rust.contains(&BookValidation));
    }

    #[test]
    fn an_unknown_id_is_refused() {
        let project = tempfile::tempdir().expect("tempdir");
        let check = |id: &str| check_excluded_ids(project.path(), &[id.to_string()]);
        check("ensure.coverage").expect("known");
        check("coverage").expect("known by its short name");
        let refused = check("ensure.speed").expect_err("unknown").to_string();
        assert!(refused.contains("ensure.coverage"), "{refused}");
    }
}

#[cfg(test)]
mod probe_stdin_tests {
    use super::*;

    /// #1472: the probe must override a caller-set stdin with /dev/null.
    #[cfg(unix)]
    #[test]
    fn probe_runs_with_null_stdin() {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", "[ /dev/stdin -ef /dev/null ]"])
            .stdin(std::process::Stdio::piped());
        assert!(probe_succeeds(&mut cmd), "probe child must get /dev/null");
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    use tempfile::TempDir;

    fn clause(id: &str, kind: ClauseKind) -> ContractClause {
        ContractClause {
            id: id.to_string(),
            description: format!("desc-{id}"),
            kind,
            falsification_method: FalsificationMethod::ManifestIntegrity,
            threshold: None,
            blocking: false,
            source: ClauseSource::Default,
        }
    }

    // ── ContractProfile::name ───────────────────────────────────────────────

    #[test]
    fn test_profile_name_universal() {
        assert_eq!(ContractProfile::Universal.name(), "Universal");
    }

    #[test]
    fn test_profile_name_rust() {
        assert_eq!(ContractProfile::Rust.name(), "Rust");
    }

    #[test]
    fn test_profile_name_pmat() {
        assert_eq!(ContractProfile::Pmat.name(), "Pmat");
    }

    #[test]
    fn test_profile_name_stack() {
        let p = ContractProfile::Stack {
            manifest_path: PathBuf::from(".dbc-stack.toml"),
        };
        assert_eq!(p.name(), "Stack");
    }

    #[test]
    fn test_profile_name_custom() {
        let p = ContractProfile::Custom {
            claim_ids: vec!["x".to_string()],
        };
        assert_eq!(p.name(), "Custom");
    }

    // ── ContractProfile::required_tools ─────────────────────────────────────

    #[test]
    fn test_required_tools_universal() {
        let tools = ContractProfile::Universal.required_tools();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "git");
    }

    #[test]
    fn test_required_tools_rust_includes_cargo_clippy_llvmcov_audit() {
        let tools = ContractProfile::Rust.required_tools();
        let names: Vec<_> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"cargo"));
        assert!(names.contains(&"cargo-clippy"));
        assert!(names.contains(&"cargo-llvm-cov"));
        assert!(names.contains(&"cargo-audit"));
    }

    // ── ContractProfile::detect ─────────────────────────────────────────────

    #[test]
    fn test_detect_returns_universal_when_dir_empty() {
        let tmp = TempDir::new().unwrap();
        // No git, no Cargo.toml, no .pmat → fallback Universal
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Universal));
    }

    #[test]
    fn test_detect_returns_rust_when_cargo_toml_present() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("Cargo.toml"), "[package]\nname=\"x\"").unwrap();
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Rust));
    }

    #[test]
    fn test_detect_returns_universal_when_only_git_present() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir(tmp.path().join(".git")).unwrap();
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Universal));
    }

    #[test]
    fn test_detect_returns_pmat_when_context_db_present() {
        let tmp = TempDir::new().unwrap();
        let pmat_dir = tmp.path().join(".pmat");
        std::fs::create_dir(&pmat_dir).unwrap();
        std::fs::write(pmat_dir.join("context.db"), "").unwrap();
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Pmat));
    }

    #[test]
    fn test_detect_returns_pmat_when_context_idx_present() {
        let tmp = TempDir::new().unwrap();
        let pmat_dir = tmp.path().join(".pmat");
        std::fs::create_dir(&pmat_dir).unwrap();
        std::fs::create_dir(pmat_dir.join("context.idx")).unwrap();
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Pmat));
    }

    #[test]
    fn test_detect_returns_stack_when_dbc_stack_toml_present() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join(".dbc-stack.toml"), "extends=[]").unwrap();
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Stack { .. }));
    }

    // Priority: Stack > Pmat > Rust > Universal — verify that Pmat doesn't shadow Stack
    #[test]
    fn test_detect_stack_wins_over_pmat() {
        let tmp = TempDir::new().unwrap();
        let pmat_dir = tmp.path().join(".pmat");
        std::fs::create_dir(&pmat_dir).unwrap();
        std::fs::write(pmat_dir.join("context.db"), "").unwrap();
        std::fs::write(tmp.path().join(".dbc-stack.toml"), "").unwrap();
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Stack { .. }));
    }

    #[test]
    fn test_detect_pmat_wins_over_rust() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("Cargo.toml"), "[package]\nname=\"x\"").unwrap();
        let pmat_dir = tmp.path().join(".pmat");
        std::fs::create_dir(&pmat_dir).unwrap();
        std::fs::write(pmat_dir.join("context.db"), "").unwrap();
        let p = ContractProfile::detect(tmp.path());
        assert!(matches!(p, ContractProfile::Pmat));
    }

    // ── classify_claims ─────────────────────────────────────────────────────

    #[test]
    fn test_classify_claims_empty() {
        let (req, ens, inv) = classify_claims(&[]);
        assert!(req.is_empty());
        assert!(ens.is_empty());
        assert!(inv.is_empty());
    }

    #[test]
    fn test_classify_claims_partitions_by_kind() {
        let clauses = vec![
            clause("r1", ClauseKind::Require),
            clause("r2", ClauseKind::Require),
            clause("e1", ClauseKind::Ensure),
            clause("i1", ClauseKind::Invariant),
            clause("i2", ClauseKind::Invariant),
            clause("i3", ClauseKind::Invariant),
        ];
        let (req, ens, inv) = classify_claims(&clauses);
        assert_eq!(req.len(), 2);
        assert_eq!(ens.len(), 1);
        assert_eq!(inv.len(), 3);
        assert!(req.iter().all(|c| matches!(c.kind, ClauseKind::Require)));
        assert!(ens.iter().all(|c| matches!(c.kind, ClauseKind::Ensure)));
        assert!(inv.iter().all(|c| matches!(c.kind, ClauseKind::Invariant)));
    }

    // ── apply_exclusions ────────────────────────────────────────────────────

    #[test]
    fn test_apply_exclusions_empty_without_keeps_all() {
        let clauses = vec![
            clause("a", ClauseKind::Require),
            clause("b", ClauseKind::Ensure),
        ];
        let (active, excluded) = apply_exclusions(clauses, &[]);
        assert_eq!(active.len(), 2);
        assert_eq!(excluded.len(), 0);
    }

    #[test]
    fn test_apply_exclusions_drops_matching_ids() {
        let clauses = vec![
            clause("a", ClauseKind::Require),
            clause("b", ClauseKind::Ensure),
            clause("c", ClauseKind::Invariant),
        ];
        let (active, excluded) = apply_exclusions(clauses, &["a".to_string(), "c".to_string()]);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "b");
        assert_eq!(excluded.len(), 2);
        assert!(excluded.iter().any(|e| e.id == "a"));
        assert!(excluded.iter().any(|e| e.id == "c"));
    }

    #[test]
    fn test_apply_exclusions_excluded_carries_flag_and_reason() {
        let clauses = vec![clause("ensure.coverage", ClauseKind::Ensure)];
        let (_, excluded) = apply_exclusions(clauses, &["ensure.coverage".to_string()]);
        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].flag, "--without ensure.coverage");
        assert_eq!(excluded[0].reason, "developer_excluded");
    }

    #[test]
    fn test_apply_exclusions_no_match_keeps_all() {
        let clauses = vec![clause("a", ClauseKind::Require)];
        let (active, excluded) = apply_exclusions(clauses, &["nonexistent".to_string()]);
        assert_eq!(active.len(), 1);
        assert_eq!(excluded.len(), 0);
    }
}
