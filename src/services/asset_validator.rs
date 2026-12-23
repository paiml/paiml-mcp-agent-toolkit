//! Asset layout validation service (R-10 remediation).
//!
//! Provides a clean API for validating non-code assets (README, Dockerfile,
//! SVG, CHANGELOG, badges, mdBook, forjar). Used by `pmat comply asset-validate`
//! and CB-1320..1326 checks.
//!
//! Spec: commit-level-contract-enforcement.md Phase 3, Asset Layout Contracts.

use std::path::Path;

/// Result of validating a single asset.
#[derive(Debug, Clone)]
pub struct AssetValidationResult {
    pub asset_type: AssetType,
    pub name: String,
    pub status: AssetStatus,
    pub message: String,
    pub issues: Vec<String>,
}

/// Supported asset types for layout contract validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetType {
    Readme,
    Dockerfile,
    Svg,
    Changelog,
    Badges,
    MdBook,
    Forjar,
}

impl AssetType {
    /// CB check ID for this asset type.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn cb_id(&self) -> &'static str {
        match self {
            Self::Readme => "CB-1320",
            Self::Dockerfile => "CB-1321",
            Self::Svg => "CB-1322",
            Self::Forjar => "CB-1323",
            Self::MdBook => "CB-1324",
            Self::Changelog => "CB-1325",
            Self::Badges => "CB-1326",
        }
    }

    /// All asset types in spec order.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn all() -> &'static [AssetType] {
        &[
            Self::Readme,
            Self::Dockerfile,
            Self::Svg,
            Self::Forjar,
            Self::MdBook,
            Self::Changelog,
            Self::Badges,
        ]
    }

    /// Parse from string (for --asset CLI flag).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "readme" => Some(Self::Readme),
            "dockerfile" => Some(Self::Dockerfile),
            "svg" => Some(Self::Svg),
            "changelog" => Some(Self::Changelog),
            "badges" => Some(Self::Badges),
            "book" | "mdbook" => Some(Self::MdBook),
            "forjar" => Some(Self::Forjar),
            _ => None,
        }
    }
}

/// Status of asset validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetStatus {
    Pass,
    Warn,
    Skip,
}

/// Validate all assets in a project and return results.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn validate_all_assets(project_path: &Path) -> Vec<AssetValidationResult> {
    AssetType::all()
        .iter()
        .map(|t| validate_asset(project_path, *t))
        .collect()
}

/// Validate a specific asset type.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn validate_asset(project_path: &Path, asset_type: AssetType) -> AssetValidationResult {
    match asset_type {
        AssetType::Readme => validate_readme(project_path),
        AssetType::Dockerfile => validate_dockerfile(project_path),
        AssetType::Svg => validate_svg(project_path),
        AssetType::Changelog => validate_changelog(project_path),
        AssetType::Badges => validate_badges(project_path),
        AssetType::MdBook => validate_mdbook(project_path),
        AssetType::Forjar => validate_forjar(project_path),
    }
}

/// Check the text of an asset. One that cannot be read was checked as an empty file, and an
/// empty Dockerfile "passes security checks".
fn check_text(
    path: &Path,
    missing: AssetValidationResult,
    check: impl FnOnce(&str) -> AssetValidationResult,
) -> AssetValidationResult {
    if !path.exists() {
        return missing;
    }
    match std::fs::read_to_string(path) {
        Ok(content) => check(&content),
        Err(error) => AssetValidationResult {
            status: AssetStatus::Warn,
            message: format!("Not checked: {error}"),
            issues: vec!["cannot be read".into()],
            ..missing
        },
    }
}

fn validate_readme(project_path: &Path) -> AssetValidationResult {
    let missing = AssetValidationResult {
        asset_type: AssetType::Readme,
        name: "README.md".into(),
        status: AssetStatus::Warn,
        message: "No README.md found".into(),
        issues: vec!["missing".into()],
    };
    check_text(&project_path.join("README.md"), missing, readme_result)
}

fn readme_result(content: &str) -> AssetValidationResult {
    let mut issues = Vec::new();

    if !content
        .lines()
        .any(|l| l.starts_with("# ") || l.contains("<h1"))
    {
        issues.push("missing title (# heading or <h1>)".into());
    }
    let lower = content.to_lowercase();
    for (name, patterns) in &[
        ("install", &["install", "getting started", "setup"][..]),
        ("usage", &["usage", "examples"][..]),
        ("license", &["license"][..]),
    ] {
        if !patterns
            .iter()
            .any(|p| lower.contains(&format!("## {}", p)))
        {
            issues.push(format!("missing section: {}", name));
        }
    }

    if issues.is_empty() {
        AssetValidationResult {
            asset_type: AssetType::Readme,
            name: "README.md".into(),
            status: AssetStatus::Pass,
            message: "README.md has required sections".into(),
            issues: vec![],
        }
    } else {
        AssetValidationResult {
            asset_type: AssetType::Readme,
            name: "README.md".into(),
            status: AssetStatus::Warn,
            message: format!("{} issue(s)", issues.len()),
            issues,
        }
    }
}

fn validate_dockerfile(project_path: &Path) -> AssetValidationResult {
    let missing = AssetValidationResult {
        asset_type: AssetType::Dockerfile,
        name: "Dockerfile".into(),
        status: AssetStatus::Skip,
        message: "No Dockerfile found".into(),
        issues: vec![],
    };
    check_text(&project_path.join("Dockerfile"), missing, dockerfile_result)
}

fn dockerfile_result(content: &str) -> AssetValidationResult {
    let mut issues = Vec::new();
    if content.contains(":latest") {
        issues.push(":latest tag used".into());
    }
    if content.contains("curl") && content.contains("bash") {
        issues.push("curl|bash pattern detected".into());
    }

    AssetValidationResult {
        asset_type: AssetType::Dockerfile,
        name: "Dockerfile".into(),
        status: if issues.is_empty() {
            AssetStatus::Pass
        } else {
            AssetStatus::Warn
        },
        message: if issues.is_empty() {
            "Dockerfile passes security checks".into()
        } else {
            format!("{} issue(s)", issues.len())
        },
        issues,
    }
}

fn svg_files(project_path: &Path) -> Vec<std::path::PathBuf> {
    ["assets", "docs", "static", "."]
        .iter()
        .filter_map(|dir| std::fs::read_dir(project_path.join(dir)).ok())
        .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "svg") && path.is_file())
        .collect()
}

fn svg_issues(path: &Path) -> Vec<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let Ok(content) = std::fs::read_to_string(path) else {
        return vec![format!("{name}: cannot be read")];
    };
    let mut issues = Vec::new();
    if !content.contains("viewBox") {
        issues.push(format!("{name}: missing viewBox"));
    }
    if !content.contains("<title") && !content.contains("aria-label") {
        issues.push(format!("{name}: no accessibility"));
    }
    issues
}

fn validate_svg(project_path: &Path) -> AssetValidationResult {
    let files = svg_files(project_path);
    let count = files.len();
    let issues: Vec<String> = files.iter().flat_map(|file| svg_issues(file)).collect();

    if count == 0 {
        AssetValidationResult {
            asset_type: AssetType::Svg,
            name: "SVG".into(),
            status: AssetStatus::Skip,
            message: "No SVG files found".into(),
            issues: vec![],
        }
    } else {
        AssetValidationResult {
            asset_type: AssetType::Svg,
            name: "SVG".into(),
            status: if issues.is_empty() {
                AssetStatus::Pass
            } else {
                AssetStatus::Warn
            },
            message: format!("{} file(s), {} issue(s)", count, issues.len()),
            issues,
        }
    }
}

fn validate_changelog(project_path: &Path) -> AssetValidationResult {
    let missing = AssetValidationResult {
        asset_type: AssetType::Changelog,
        name: "CHANGELOG.md".into(),
        status: AssetStatus::Skip,
        message: "No CHANGELOG.md".into(),
        issues: vec![],
    };
    check_text(
        &project_path.join("CHANGELOG.md"),
        missing,
        changelog_result,
    )
}

fn changelog_result(content: &str) -> AssetValidationResult {
    let lower = content.to_lowercase();
    let has_format = lower.contains("## [") || lower.contains("# changelog");

    AssetValidationResult {
        asset_type: AssetType::Changelog,
        name: "CHANGELOG.md".into(),
        status: if has_format {
            AssetStatus::Pass
        } else {
            AssetStatus::Warn
        },
        message: if has_format {
            "Keep-a-Changelog format".into()
        } else {
            "Missing version headings".into()
        },
        issues: if has_format {
            vec![]
        } else {
            vec!["no version headings".into()]
        },
    }
}

fn validate_badges(project_path: &Path) -> AssetValidationResult {
    let missing = AssetValidationResult {
        asset_type: AssetType::Badges,
        name: "Badges".into(),
        status: AssetStatus::Skip,
        message: "No README.md".into(),
        issues: vec![],
    };
    check_text(&project_path.join("README.md"), missing, badges_result)
}

fn badges_result(content: &str) -> AssetValidationResult {
    let mut missing = Vec::new();
    // Match the same patterns as CB-1326 inline check
    let ci_patterns = [
        "actions/workflows",
        "github.com/",
        "ci.svg",
        "build.svg",
        "passing",
        "ci.yml",
    ];
    if !ci_patterns.iter().any(|p| content.contains(p)) {
        missing.push("CI status".into());
    }
    let version_patterns = ["crates.io", "version", "crate-", "crate"];
    if !version_patterns.iter().any(|p| content.contains(p)) {
        missing.push("version/crate".into());
    }
    if !content.to_lowercase().contains("license") {
        missing.push("license".into());
    }

    AssetValidationResult {
        asset_type: AssetType::Badges,
        name: "Badges".into(),
        status: if missing.is_empty() {
            AssetStatus::Pass
        } else {
            AssetStatus::Warn
        },
        message: if missing.is_empty() {
            "Required badges present".into()
        } else {
            format!("Missing: {}", missing.join(", "))
        },
        issues: missing,
    }
}

/// The first link of every line that names a file that does not exist.
fn broken_links(content: &str, folder: &Path) -> Vec<String> {
    let link_of = |line: &str| {
        let (_, rest) = line.split_once("](")?;
        rest.split_once(')').map(|(link, _)| link.to_string())
    };
    content
        .lines()
        .filter_map(link_of)
        .filter(|link| !link.starts_with("http") && !link.starts_with('#'))
        .filter(|link| {
            let file = link.split('#').next().unwrap_or(link);
            !folder.join(file).exists()
        })
        .collect()
}

fn validate_mdbook(project_path: &Path) -> AssetValidationResult {
    let source = project_path.join("book/src");
    let missing = AssetValidationResult {
        asset_type: AssetType::MdBook,
        name: "mdBook".into(),
        status: AssetStatus::Skip,
        message: "No book/src/SUMMARY.md".into(),
        issues: vec![],
    };
    check_text(&source.join("SUMMARY.md"), missing, |content| {
        mdbook_result(content, &source)
    })
}

fn mdbook_result(content: &str, source: &Path) -> AssetValidationResult {
    let broken = broken_links(content, source);

    AssetValidationResult {
        asset_type: AssetType::MdBook,
        name: "mdBook".into(),
        status: if broken.is_empty() {
            AssetStatus::Pass
        } else {
            AssetStatus::Warn
        },
        message: if broken.is_empty() {
            "SUMMARY.md links valid".into()
        } else {
            format!("{} broken link(s)", broken.len())
        },
        issues: broken,
    }
}

fn validate_forjar(project_path: &Path) -> AssetValidationResult {
    let yaml = project_path.join("forjar.yaml");
    let path = if yaml.exists() {
        yaml
    } else {
        project_path.join("forjar.toml")
    };
    let missing = AssetValidationResult {
        asset_type: AssetType::Forjar,
        name: "forjar".into(),
        status: AssetStatus::Skip,
        message: "No forjar.yaml or forjar.toml".into(),
        issues: vec![],
    };
    check_text(&path, missing, forjar_result)
}

fn forjar_result(content: &str) -> AssetValidationResult {
    let mut issues = Vec::new();
    let secret_patterns = ["password:", "secret:", "api_key:", "token:"];
    for pattern in &secret_patterns {
        if content.contains(pattern) && !content.contains("${") && !content.contains("env(") {
            issues.push(format!(
                "possible plaintext {}",
                pattern.trim_end_matches(':')
            ));
        }
    }

    AssetValidationResult {
        asset_type: AssetType::Forjar,
        name: "forjar".into(),
        status: if issues.is_empty() {
            AssetStatus::Pass
        } else {
            AssetStatus::Warn
        },
        message: if issues.is_empty() {
            "Forjar config passes checks".into()
        } else {
            format!("{} issue(s)", issues.len())
        },
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_an_asset_that_cannot_be_read_does_not_pass() {
        let dir = tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("book/src")).expect("mkdir");
        for file in ["Dockerfile", "book/src/SUMMARY.md", "forjar.yaml", "a.svg"] {
            std::fs::write(dir.path().join(file), [0xff, 0xfe]).expect(file);
        }
        for asset in [
            AssetType::Dockerfile,
            AssetType::MdBook,
            AssetType::Forjar,
            AssetType::Svg,
        ] {
            let result = validate_asset(dir.path(), asset);
            assert_eq!(result.status, AssetStatus::Warn, "{}", result.name);
            assert!(
                result.issues[0].ends_with("cannot be read"),
                "{}",
                result.name
            );
        }
    }

    #[test]
    fn test_validate_all_empty_project() {
        let dir = tempdir().unwrap();
        let results = validate_all_assets(dir.path());
        assert_eq!(results.len(), 7);
        // Most should be Skip or Warn (no files)
        let skips = results
            .iter()
            .filter(|r| r.status == AssetStatus::Skip)
            .count();
        assert!(skips >= 4); // SVG, book, forjar, changelog should skip
    }

    #[test]
    fn test_validate_readme_with_sections() {
        let dir = tempdir().unwrap();
        std::fs::write(
            dir.path().join("README.md"),
            "# Project\n\n## Installation\n\n## Usage\n\n## License\nMIT\n",
        )
        .unwrap();
        let result = validate_asset(dir.path(), AssetType::Readme);
        assert_eq!(result.status, AssetStatus::Pass);
    }

    #[test]
    fn test_validate_dockerfile_latest() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("Dockerfile"), "FROM ubuntu:latest\n").unwrap();
        let result = validate_asset(dir.path(), AssetType::Dockerfile);
        assert_eq!(result.status, AssetStatus::Warn);
        assert!(result.issues.iter().any(|i| i.contains(":latest")));
    }

    #[test]
    fn test_asset_type_from_str() {
        assert_eq!(AssetType::parse("readme"), Some(AssetType::Readme));
        assert_eq!(AssetType::parse("DOCKERFILE"), Some(AssetType::Dockerfile));
        assert_eq!(AssetType::parse("mdbook"), Some(AssetType::MdBook));
        assert_eq!(AssetType::parse("unknown"), None);
    }

    #[test]
    fn test_asset_type_cb_ids() {
        assert_eq!(AssetType::Readme.cb_id(), "CB-1320");
        assert_eq!(AssetType::Badges.cb_id(), "CB-1326");
    }
}
