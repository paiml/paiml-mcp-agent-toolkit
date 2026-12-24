#![cfg_attr(coverage_nightly, coverage(off))]
//! Configuration command handlers for new CLI interface
//!
//! Following TDD approach for Sprint 80: Pre-commit Hook Management as Core Feature
//! Implements single source of truth configuration access as specified in:
//! docs/specifications/pre-commit-hooks-spec.md

use crate::cli::commands::{ConfigCommands, ConfigFormat};
use crate::services::configuration_service::{ConfigLoadStatus, ConfigurationService, PmatConfig};
use anyhow::Result;
use std::path::PathBuf;

/// Configuration command interface implementation
pub struct ConfigCommand {
    config_path: PathBuf,
}

impl ConfigCommand {
    /// Create new config command with specified config file
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(config_path: PathBuf) -> Self {
        Self { config_path }
    }

    /// Configuration as read from the file this command was pointed at.
    ///
    /// The path used to be dropped on the floor (`_config_path`) and every
    /// reader went to the global service, so `--config-path` and the values
    /// written by `config --set` had no effect on what was reported.
    fn config(&self) -> Result<PmatConfig> {
        ConfigurationService::new(Some(self.config_path.clone())).get_config()
    }

    /// Show complete configuration in specified format
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn show(&self, format: ConfigFormat) -> Result<String> {
        let config = self.config()?;

        match format {
            ConfigFormat::Json => Ok(serde_json::to_string_pretty(&config)?),
            ConfigFormat::Toml => Ok(toml::to_string_pretty(&config)?),
            ConfigFormat::Env => Ok(self.to_env_format(&config)?),
        }
    }

    /// Get specific configuration value by key path
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn get(&self, key: &str) -> Result<String> {
        let config = self.config()?;

        self.get_config_value(&config, key)
    }

    /// Validate configuration file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn validate(&self) -> Result<ValidationResult> {
        let service = ConfigurationService::new(Some(self.config_path.clone()));
        if let ConfigLoadStatus::Unparsable(reason) = service.load_status() {
            return Ok(ValidationResult {
                is_valid: false,
                errors: vec![reason.clone()],
                warnings: Vec::new(),
            });
        }
        let config = service.get_config()?;

        let mut errors = Vec::new();
        let warnings = Vec::new();

        // Validate quality gates configuration
        if config.quality.max_complexity == 0 {
            errors.push("Quality: max_complexity must be > 0".to_string());
        }

        if config.quality.min_coverage > 100.0 || config.quality.min_coverage < 0.0 {
            errors.push("Quality: min_coverage must be between 0 and 100".to_string());
        }

        // Validate system configuration
        if config.system.project_name.is_empty() {
            errors.push("System: project_name cannot be empty".to_string());
        }

        if config.system.max_concurrent_operations == 0 {
            errors.push("System: max_concurrent_operations must be > 0".to_string());
        }

        // Validate hooks configuration if present
        // For now, we'll assume valid configuration

        Ok(ValidationResult {
            is_valid: errors.is_empty(),
            errors,
            warnings,
        })
    }

    /// Convert configuration to environment variable format
    fn to_env_format(&self, config: &PmatConfig) -> Result<String> {
        let mut env_vars = Vec::new();

        // Hooks configuration: pmat has no such settings of its own
        for (name, key) in [
            ("PMAT_HOOKS_ENABLED", "hooks.enabled"),
            ("PMAT_HOOKS_AUTO_INSTALL", "hooks.auto_install"),
            (
                "PMAT_MAX_SATD_COMMENTS",
                "hooks.quality_gates.max_satd_comments",
            ),
        ] {
            env_vars.extend(
                self.value_in_file(key)
                    .map(|value| format!("{name}={value}")),
            );
        }

        // Quality gates configuration
        env_vars.push(format!(
            "PMAT_MAX_CYCLOMATIC_COMPLEXITY={}",
            config.quality.max_complexity
        ));
        env_vars.push(format!(
            "PMAT_MAX_COGNITIVE_COMPLEXITY={}",
            config.quality.max_cognitive_complexity
        ));
        env_vars.push(format!(
            "PMAT_MIN_TEST_COVERAGE={}",
            config.quality.min_coverage as u32
        ));

        Ok(env_vars.join("\n"))
    }

    /// A value that is in the configuration file but that pmat has no setting for, such as
    /// `hooks.auto_install`. These were printed as constants, whatever the file said.
    fn value_in_file(&self, key: &str) -> Option<String> {
        let text = std::fs::read_to_string(&self.config_path).ok()?;
        let root: toml::Value = toml::from_str(&text).ok()?;
        let value = key.split('.').try_fold(&root, |at, part| at.get(part))?;
        Some(value.as_str().map_or(value.to_string(), str::to_string))
    }

    /// Get specific configuration value by dot notation path
    ///
    /// The read-by-key surface used to be five hardcoded `hooks.*` slices, none of
    /// which `config show` ever emits — so every key a user could actually see in the
    /// dump (`quality.max_complexity`, …) answered "not found". The lookup now walks
    /// the same serialization `show` prints, and the legacy `hooks.*` names are kept
    /// as aliases so existing callers keep working.
    fn get_config_value(&self, config: &PmatConfig, key: &str) -> Result<String> {
        let parts: Vec<&str> = key.split('.').collect();

        match parts.as_slice() {
            ["hooks", "quality_gates", "max_cyclomatic_complexity"] => {
                return Ok(config.quality.max_complexity.to_string())
            }
            ["hooks", "quality_gates", "max_cognitive_complexity"] => {
                return Ok(config.quality.max_cognitive_complexity.to_string())
            }
            ["hooks", "quality_gates", "min_test_coverage"] => {
                return Ok(config.quality.min_coverage.to_string())
            }
            ["hooks", ..] => {
                return self
                    .value_in_file(key)
                    .ok_or_else(|| anyhow::anyhow!("Configuration key '{key}' not found"))
            }
            _ => {}
        }

        let root = serde_json::to_value(config)?;
        let mut cursor = &root;
        for part in &parts {
            let next = match cursor {
                serde_json::Value::Object(map) => map.get(*part),
                serde_json::Value::Array(items) => {
                    part.parse::<usize>().ok().and_then(|i| items.get(i))
                }
                _ => None,
            };
            cursor = next.ok_or_else(|| anyhow::anyhow!("Configuration key '{key}' not found"))?;
        }

        Ok(match cursor {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        })
    }
}

/// Configuration validation result
#[derive(Debug, PartialEq)]
pub struct ValidationResult {
    pub is_valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Handle config subcommand
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub async fn handle_config_command(cmd: &ConfigCommands) -> Result<()> {
    match cmd {
        ConfigCommands::Show { format } => handle_show(format).await,
        ConfigCommands::Get { key } => handle_get(key).await,
        ConfigCommands::Validate { fix } => handle_validate(*fix).await,
        ConfigCommands::Sources => handle_sources(),
    }
}

/// Handle config show command
async fn handle_show(format: &ConfigFormat) -> Result<()> {
    let config_path = std::env::current_dir()?.join("pmat.toml");
    let config_cmd = ConfigCommand::new(config_path);
    let result = config_cmd.show(format.clone()).await?;
    println!("{result}");
    Ok(())
}

/// Handle config get command
async fn handle_get(key: &str) -> Result<()> {
    let config_path = std::env::current_dir()?.join("pmat.toml");
    let config_cmd = ConfigCommand::new(config_path);
    let result = config_cmd.get(key).await?;
    println!("{result}");
    Ok(())
}

/// Configuration fix information for extracted error handling
#[derive(Debug, Clone)]
struct ConfigFixInfo {
    field_name: String,
    _new_value: String,
    description: String,
}

/// Extract configuration error handler (complexity ≤10)
/// Returns fix information for known config errors, None for unknown errors
//
// Wave 39 PR28: contract added — output is one of 5 outcomes (4 known fixes
// or None). Deterministic on input string.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
fn extract_config_error_handler(error_msg: &str) -> Option<ConfigFixInfo> {
    if error_msg.contains("max_complexity must be > 0") {
        return Some(ConfigFixInfo {
            field_name: "quality.max_complexity".to_string(),
            _new_value: "20".to_string(),
            description: "Set max_complexity to 20".to_string(),
        });
    }

    if error_msg.contains("min_coverage must be between 0 and 100") {
        return Some(ConfigFixInfo {
            field_name: "quality.min_coverage".to_string(),
            _new_value: "clamp(0.0, 100.0)".to_string(),
            description: "Clamped min_coverage to valid range".to_string(),
        });
    }

    if error_msg.contains("project_name cannot be empty") {
        return Some(ConfigFixInfo {
            field_name: "system.project_name".to_string(),
            _new_value: "pmat-project".to_string(),
            description: "Set default project name".to_string(),
        });
    }

    if error_msg.contains("max_concurrent_operations must be > 0") {
        return Some(ConfigFixInfo {
            field_name: "system.max_concurrent_operations".to_string(),
            _new_value: "4".to_string(),
            description: "Set max_concurrent_operations to 4".to_string(),
        });
    }

    None
}

/// Apply configuration fixes (complexity ≤10)
/// Returns list of successful fix descriptions
async fn apply_config_fixes(errors: &[String], config: &mut PmatConfig) -> Result<Vec<String>> {
    let mut fixed_issues = Vec::new();

    for error in errors {
        if let Some(fix_info) = extract_config_error_handler(error) {
            apply_single_fix(&fix_info, config);
            fixed_issues.push(fix_info.description);
        }
    }

    Ok(fixed_issues)
}

/// Apply a single configuration fix (complexity ≤10)
fn apply_single_fix(fix_info: &ConfigFixInfo, config: &mut PmatConfig) {
    match fix_info.field_name.as_str() {
        "quality.max_complexity" => {
            config.quality.max_complexity = 20;
        }
        "quality.min_coverage" => {
            config.quality.min_coverage = config.quality.min_coverage.clamp(0.0, 100.0);
        }
        "system.project_name" if config.system.project_name.is_empty() => {
            config.system.project_name = "pmat-project".to_string();
        }
        "system.max_concurrent_operations" if config.system.max_concurrent_operations == 0 => {
            config.system.max_concurrent_operations = 4;
        }
        _ => {} // Unknown fix - skip
    }
}

/// Handle config validate command (refactored with complexity ≤10)
async fn handle_validate(fix: bool) -> Result<()> {
    validate_file(&std::env::current_dir()?.join("pmat.toml"), fix).await
}

/// Validate a configuration file, after fixing the values that have a fix if `fix` is set.
async fn validate_file(config_path: &std::path::Path, fix: bool) -> Result<()> {
    let config_cmd = ConfigCommand::new(config_path.to_path_buf());
    let mut result = config_cmd.validate().await?;

    if fix && !result.is_valid {
        println!("🔧 Auto-fix enabled, attempting to fix configuration issues...");
        let service = ConfigurationService::new(Some(config_path.to_path_buf()));
        let mut fixed_config = service.get_config()?;
        let fixed_issues = apply_config_fixes(&result.errors, &mut fixed_config).await?;
        if !fixed_issues.is_empty() {
            service
                .update_config(|config| {
                    *config = fixed_config;
                    Ok(())
                })
                .await?;
            println!("✅ Fixed issues: {}", fixed_issues.join(", "));
            println!("📝 Updated configuration file: {}", config_path.display());
            result = config_cmd.validate().await?;
        }
    }

    print_validation_result(&result)
}

/// Print validation result
fn print_validation_result(result: &ValidationResult) -> Result<()> {
    if result.is_valid {
        println!("✅ Configuration is valid");
    } else {
        println!("❌ Configuration validation failed:");
        for error in &result.errors {
            println!("  - {error}");
        }
        return Err(anyhow::anyhow!("Configuration validation failed"));
    }
    Ok(())
}

/// Handle config sources command
fn handle_sources() -> Result<()> {
    println!("📍 Configuration Sources (in precedence order):");
    println!("  1. pmat.toml (current directory)");
    println!("  2. Default configuration");
    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn create_test_config() -> (TempDir, PathBuf) {
        let temp_dir = tempfile::tempdir().unwrap();
        let config_path = temp_dir.path().join("pmat.toml");

        let sample_config = r#"
[system]
project_name = "test"
max_concurrent_operations = 4

[quality]
max_complexity = 30
max_cognitive_complexity = 25
min_coverage = 80.0

[analysis]
max_file_size = 1048576
timeout_seconds = 300

[performance]
test_iterations = 3

[mcp]
server_name = "pmat"
request_timeout_seconds = 30
"#;

        std::fs::write(&config_path, sample_config).unwrap();
        (temp_dir, config_path)
    }

    #[tokio::test]
    async fn test_config_show_formats() {
        let (_temp_dir, config_path) = create_test_config();
        let config_cmd = ConfigCommand::new(config_path);

        // Test JSON format
        let json_result = config_cmd.show(ConfigFormat::Json).await;
        assert!(json_result.is_ok());

        // Test TOML format
        let toml_result = config_cmd.show(ConfigFormat::Toml).await;
        assert!(toml_result.is_ok());

        // Test Env format
        let env_result = config_cmd.show(ConfigFormat::Env).await;
        assert!(env_result.is_ok());
    }

    #[tokio::test]
    async fn test_config_reads_the_file_it_was_given() {
        // Regression: the path handed to ConfigCommand::new was discarded and
        // every reader answered from the global default config, so a value
        // persisted by `config --set` was never reported back.
        let temp_dir = tempfile::tempdir().unwrap();
        let config_path = temp_dir.path().join("pmat.toml");
        let mut on_disk =
            crate::services::configuration_service::ConfigurationService::default_config();
        on_disk.quality.max_complexity = 5;
        std::fs::write(&config_path, toml::to_string_pretty(&on_disk).unwrap()).unwrap();

        let config_cmd = ConfigCommand::new(config_path);

        let value = config_cmd
            .get("hooks.quality_gates.max_cyclomatic_complexity")
            .await
            .unwrap();
        assert_eq!(value, "5");

        let shown = config_cmd.show(ConfigFormat::Env).await.unwrap();
        assert!(
            shown.contains("PMAT_MAX_CYCLOMATIC_COMPLEXITY=5"),
            "show() must report the on-disk value, got:\n{shown}"
        );
    }

    /// `hooks.auto_install` was "true" and the pattern `PMAT-[0-9]{4}` for every project.
    #[tokio::test]
    async fn test_hook_settings_come_from_the_file() {
        let (_temp_dir, config_path) = create_test_config();
        let config_cmd = ConfigCommand::new(config_path.clone());
        assert!(config_cmd.get("hooks.auto_install").await.is_err());
        let shown = config_cmd.show(ConfigFormat::Env).await.expect("env");
        assert!(!shown.contains("PMAT_HOOKS_"), "{shown}");
        assert!(!shown.contains("PMAT_MAX_SATD_COMMENTS"), "{shown}");

        let mut text = std::fs::read_to_string(&config_path).expect("pmat.toml");
        text.push_str("\n[hooks]\nauto_install = false\n");
        text.push_str("[hooks.documentation]\ntask_id_pattern = \"ABC-[0-9]+\"\n");
        std::fs::write(&config_path, text).expect("pmat.toml");
        for (key, value) in [
            ("hooks.auto_install", "false"),
            ("hooks.documentation.task_id_pattern", "ABC-[0-9]+"),
        ] {
            assert_eq!(config_cmd.get(key).await.expect(key), value);
        }
        let shown = config_cmd.show(ConfigFormat::Env).await.expect("env");
        assert!(shown.contains("PMAT_HOOKS_AUTO_INSTALL=false"), "{shown}");
    }

    #[tokio::test]
    async fn test_config_get_values() {
        let (_temp_dir, config_path) = create_test_config();
        let config_cmd = ConfigCommand::new(config_path);

        // Test getting specific values
        let result = config_cmd
            .get("hooks.quality_gates.max_cyclomatic_complexity")
            .await;
        assert!(result.is_ok());
    }

    /// Every key `config show` prints must be readable with `config get`; the
    /// old hardcoded `hooks.*` match answered "not found" for all of them.
    #[tokio::test]
    async fn test_config_get_resolves_keys_visible_in_show() {
        let temp_dir = tempfile::tempdir().unwrap();
        let config_path = temp_dir.path().join("pmat.toml");
        let mut on_disk =
            crate::services::configuration_service::ConfigurationService::default_config();
        on_disk.quality.max_complexity = 7;
        on_disk.quality.max_cognitive_complexity = 9;
        on_disk.system.project_name = "fixture".to_string();
        std::fs::write(&config_path, toml::to_string_pretty(&on_disk).unwrap()).unwrap();

        let config_cmd = ConfigCommand::new(config_path);

        // Exactly the keys `config show` prints.
        let shown = config_cmd.show(ConfigFormat::Json).await.unwrap();
        assert!(shown.contains("\"max_complexity\""), "{shown}");

        assert_eq!(config_cmd.get("quality.max_complexity").await.unwrap(), "7");
        assert_eq!(
            config_cmd
                .get("quality.max_cognitive_complexity")
                .await
                .unwrap(),
            "9"
        );
        assert_eq!(
            config_cmd.get("system.project_name").await.unwrap(),
            "fixture"
        );

        // A key that is genuinely absent must still be an error, not a fabricated value.
        assert!(config_cmd.get("quality.no_such_key").await.is_err());
    }

    #[tokio::test]
    async fn test_config_validation() {
        let (_temp_dir, config_path) = create_test_config();
        let config_cmd = ConfigCommand::new(config_path);

        let result = config_cmd.validate().await;
        assert!(result.is_ok());
        let validation = result.unwrap();
        assert!(validation.is_valid);
    }

    // ── Wave 39 PR28: extract_config_error_handler + apply_single_fix ───────

    /// GH-2710: `--fix` changes the broken value and nothing else.
    #[tokio::test]
    async fn validate_fix_changes_only_the_broken_value() {
        let (_dir, path) = create_test_config();
        let read = || std::fs::read_to_string(&path).expect("read");
        let good = read() + "\n[custom]\nteam = \"blue\" # ours\n";
        let broken = good.replace("max_complexity = 30", "max_complexity = 0 # why?");
        std::fs::write(&path, &broken).expect("write");

        assert!(validate_file(&path, false).await.is_err());
        assert_eq!(read(), broken);
        validate_file(&path, true).await.expect("fixed");
        assert_eq!(
            read(),
            broken.replace("max_complexity = 0", "max_complexity = 20")
        );
    }

    #[tokio::test]
    async fn a_file_with_a_syntax_error_is_invalid_and_stays() {
        let (_dir, path) = create_test_config();
        std::fs::write(&path, "max = ][\n").expect("write");
        for fix in [false, true] {
            assert!(validate_file(&path, fix).await.is_err());
            assert_eq!(std::fs::read_to_string(&path).expect("read"), "max = ][\n");
        }
    }

    #[test]
    fn test_extract_config_error_handler_max_complexity() {
        let info = extract_config_error_handler("max_complexity must be > 0").unwrap();
        assert_eq!(info.field_name, "quality.max_complexity");
        assert!(info.description.contains("max_complexity"));
    }

    #[test]
    fn test_extract_config_error_handler_min_coverage() {
        let info = extract_config_error_handler("min_coverage must be between 0 and 100").unwrap();
        assert_eq!(info.field_name, "quality.min_coverage");
    }

    #[test]
    fn test_extract_config_error_handler_project_name() {
        let info = extract_config_error_handler("project_name cannot be empty").unwrap();
        assert_eq!(info.field_name, "system.project_name");
    }

    #[test]
    fn test_extract_config_error_handler_max_concurrent() {
        let info = extract_config_error_handler("max_concurrent_operations must be > 0").unwrap();
        assert_eq!(info.field_name, "system.max_concurrent_operations");
    }

    #[test]
    fn test_extract_config_error_handler_unknown_returns_none() {
        // PIN: matcher uses substring `contains` so unknown errors return None.
        assert!(extract_config_error_handler("totally unknown error").is_none());
        assert!(extract_config_error_handler("").is_none());
    }

    #[test]
    fn test_extract_config_error_handler_first_match_wins() {
        // PIN: error message containing two known patterns matches the FIRST
        // one in the if-chain. With the current order, max_complexity is
        // checked first so it wins.
        let info = extract_config_error_handler(
            "max_complexity must be > 0 AND project_name cannot be empty",
        )
        .unwrap();
        assert_eq!(info.field_name, "quality.max_complexity");
    }

    // ── apply_single_fix ────────────────────────────────────────────────────

    fn make_default_config() -> PmatConfig {
        crate::services::configuration_service::ConfigurationService::default_config()
    }

    #[test]
    fn test_apply_single_fix_max_complexity_sets_to_20() {
        let mut config = make_default_config();
        config.quality.max_complexity = 0; // invalid
        let fix = ConfigFixInfo {
            field_name: "quality.max_complexity".to_string(),
            _new_value: "20".to_string(),
            description: "fix".to_string(),
        };
        apply_single_fix(&fix, &mut config);
        // PIN: hardcoded to 20 (not from _new_value field).
        assert_eq!(config.quality.max_complexity, 20);
    }

    #[test]
    fn test_apply_single_fix_min_coverage_clamps() {
        let mut config = make_default_config();
        config.quality.min_coverage = 150.0; // out of range
        let fix = ConfigFixInfo {
            field_name: "quality.min_coverage".to_string(),
            _new_value: String::new(),
            description: String::new(),
        };
        apply_single_fix(&fix, &mut config);
        // PIN: clamped to [0.0, 100.0].
        assert_eq!(config.quality.min_coverage, 100.0);
    }

    #[test]
    fn test_apply_single_fix_min_coverage_negative_clamped_to_zero() {
        let mut config = make_default_config();
        config.quality.min_coverage = -10.0;
        let fix = ConfigFixInfo {
            field_name: "quality.min_coverage".to_string(),
            _new_value: String::new(),
            description: String::new(),
        };
        apply_single_fix(&fix, &mut config);
        assert_eq!(config.quality.min_coverage, 0.0);
    }

    #[test]
    fn test_apply_single_fix_project_name_only_when_empty() {
        // PIN: guard clause `if config.system.project_name.is_empty()` means
        // a non-empty name is NOT overwritten.
        let mut config = make_default_config();
        config.system.project_name = "my-real-project".to_string();
        let fix = ConfigFixInfo {
            field_name: "system.project_name".to_string(),
            _new_value: String::new(),
            description: String::new(),
        };
        apply_single_fix(&fix, &mut config);
        assert_eq!(config.system.project_name, "my-real-project");
    }

    #[test]
    fn test_apply_single_fix_project_name_set_when_empty() {
        let mut config = make_default_config();
        config.system.project_name = String::new();
        let fix = ConfigFixInfo {
            field_name: "system.project_name".to_string(),
            _new_value: String::new(),
            description: String::new(),
        };
        apply_single_fix(&fix, &mut config);
        assert_eq!(config.system.project_name, "pmat-project");
    }

    #[test]
    fn test_apply_single_fix_max_concurrent_only_when_zero() {
        // PIN: guard clause `if == 0` means a non-zero value is NOT overwritten.
        let mut config = make_default_config();
        config.system.max_concurrent_operations = 16;
        let fix = ConfigFixInfo {
            field_name: "system.max_concurrent_operations".to_string(),
            _new_value: String::new(),
            description: String::new(),
        };
        apply_single_fix(&fix, &mut config);
        assert_eq!(config.system.max_concurrent_operations, 16);
    }

    #[test]
    fn test_apply_single_fix_max_concurrent_set_when_zero() {
        let mut config = make_default_config();
        config.system.max_concurrent_operations = 0;
        let fix = ConfigFixInfo {
            field_name: "system.max_concurrent_operations".to_string(),
            _new_value: String::new(),
            description: String::new(),
        };
        apply_single_fix(&fix, &mut config);
        assert_eq!(config.system.max_concurrent_operations, 4);
    }

    #[test]
    fn test_apply_single_fix_unknown_field_no_op() {
        // PIN: unknown field_name falls through to `_ => {}` no-op.
        let mut config = make_default_config();
        let original_complexity = config.quality.max_complexity;
        let fix = ConfigFixInfo {
            field_name: "unknown.thing".to_string(),
            _new_value: String::new(),
            description: String::new(),
        };
        apply_single_fix(&fix, &mut config);
        assert_eq!(config.quality.max_complexity, original_complexity);
    }
}
