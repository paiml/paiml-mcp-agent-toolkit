#![cfg_attr(coverage_nightly, coverage(off))]
//! Pattern helper utilities for include/exclude functionality
//!
//! Provides utilities to normalize and validate include/exclude patterns
//! across different command interfaces.

use anyhow::{anyhow, Result};

/// Convert optional string patterns to vector format for `FileFilter`
#[must_use]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn normalize_patterns(
    include: &Option<String>,
    exclude: &Option<String>,
) -> (Vec<String>, Vec<String>) {
    let include_vec = include
        .as_ref()
        .map(|s| vec![s.clone()])
        .unwrap_or_default();

    let exclude_vec = exclude
        .as_ref()
        .map(|s| vec![s.clone()])
        .unwrap_or_default();

    (include_vec, exclude_vec)
}

/// Convert vector patterns to handle comma-separated values
#[must_use]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn expand_patterns(patterns: &[String]) -> Vec<String> {
    patterns
        .iter()
        .flat_map(|pattern| {
            if pattern.contains(',') {
                pattern.split(',').map(|s| s.trim().to_string()).collect()
            } else {
                vec![pattern.clone()]
            }
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// Validate that glob patterns are syntactically correct
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn validate_patterns(patterns: &[String]) -> Result<()> {
    use globset::Glob;

    for pattern in patterns {
        Glob::new(pattern).map_err(|e| anyhow!("Invalid glob pattern '{pattern}': {e}"))?;
    }

    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_patterns() {
        let (inc, exc) =
            normalize_patterns(&Some("**/*.rs".to_string()), &Some("target/**".to_string()));

        assert_eq!(inc, vec!["**/*.rs"]);
        assert_eq!(exc, vec!["target/**"]);

        let (inc, exc) = normalize_patterns(&None, &None);
        assert!(inc.is_empty());
        assert!(exc.is_empty());
    }

    #[test]
    fn test_expand_patterns() {
        let patterns = vec!["**/*.rs,**/*.py".to_string(), "src/**".to_string()];
        let expanded = expand_patterns(&patterns);

        assert_eq!(expanded, vec!["**/*.rs", "**/*.py", "src/**"]);
    }

    #[test]
    fn test_validate_patterns() {
        let valid = vec!["**/*.rs".to_string(), "src/**".to_string()];
        assert!(validate_patterns(&valid).is_ok());

        let invalid = vec!["**/*[invalid".to_string()];
        assert!(validate_patterns(&invalid).is_err());
    }
}
