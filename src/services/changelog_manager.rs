#![cfg_attr(coverage_nightly, coverage(off))]
// Changelog manager for workflow integration (Issue #75 Phase 7)
//
// Manages automatic CHANGELOG.md updates based on work item labels and types.

use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

/// Changelog category based on work item labels
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeCategory {
    Added,
    Changed,
    Deprecated,
    Removed,
    Fixed,
    Security,
}

impl ChangeCategory {
    /// Infer category from GitHub labels
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn from_labels(labels: &[String]) -> Option<Self> {
        for label in labels {
            let lower = label.to_lowercase();
            if lower.contains("feature") || lower.contains("enhancement") {
                return Some(ChangeCategory::Added);
            }
            if lower.contains("bug") || lower.contains("fix") {
                return Some(ChangeCategory::Fixed);
            }
            if lower.contains("security") {
                return Some(ChangeCategory::Security);
            }
            if lower.contains("breaking") || lower.contains("change") {
                return Some(ChangeCategory::Changed);
            }
            if lower.contains("deprecat") {
                return Some(ChangeCategory::Deprecated);
            }
            if lower.contains("removal") {
                return Some(ChangeCategory::Removed);
            }
        }
        None
    }

    /// Get section header for changelog
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn section_header(&self) -> &'static str {
        match self {
            ChangeCategory::Added => "### Added",
            ChangeCategory::Changed => "### Changed",
            ChangeCategory::Deprecated => "### Deprecated",
            ChangeCategory::Removed => "### Removed",
            ChangeCategory::Fixed => "### Fixed",
            ChangeCategory::Security => "### Security",
        }
    }
}

/// Changelog entry
#[derive(Debug, Clone)]
pub struct ChangelogEntry {
    pub category: ChangeCategory,
    pub description: String,
    pub issue_number: Option<u64>,
}

impl ChangelogEntry {
    /// Create new changelog entry
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(category: ChangeCategory, description: String, issue_number: Option<u64>) -> Self {
        Self {
            category,
            description,
            issue_number,
        }
    }

    /// Format entry as markdown line
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn to_markdown(&self) -> String {
        if let Some(issue) = self.issue_number {
            format!("- {} (#{})", self.description, issue)
        } else {
            format!("- {}", self.description)
        }
    }
}

/// Add entry to CHANGELOG.md
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn add_to_changelog(project_path: &PathBuf, entry: ChangelogEntry) -> Result<()> {
    let changelog_path = project_path.join("CHANGELOG.md");

    // Create CHANGELOG.md if it doesn't exist
    if !changelog_path.exists() {
        create_changelog(&changelog_path)?;
    }

    let content = fs::read_to_string(&changelog_path).context("Failed to read CHANGELOG.md")?;

    // Find or create Unreleased section
    let updated_content = insert_entry(&content, &entry);

    fs::write(&changelog_path, updated_content).context("Failed to write CHANGELOG.md")?;

    Ok(())
}

/// Create new CHANGELOG.md with standard structure
fn create_changelog(path: &PathBuf) -> Result<()> {
    let template = r#"# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

### Changed

### Deprecated

### Removed

### Fixed

### Security
"#;

    fs::write(path, template)?;
    Ok(())
}

/// Put the entry under its heading in "Unreleased". Every other byte stays as it is.
///
/// The newest entry comes first. A heading that is missing is added, and so is
/// "Unreleased" itself, before the newest release.
fn insert_entry(content: &str, entry: &ChangelogEntry) -> String {
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let find = |from: usize, to: usize, test: &dyn Fn(&str) -> bool| {
        (from..to).find(|&i| test(lines[i].trim_end()))
    };
    let blank = |i: usize| lines[i].trim().is_empty();
    // Where text goes that ends the lines `from..to`: after the last line that is not blank.
    let end_of = |from: usize, to: usize| {
        (from..to)
            .rev()
            .find(|&i| !blank(i))
            .map_or(from, |i| i + 1)
    };

    let heading = entry.category.section_header();
    let item = entry.to_markdown();
    let all = lines.len();
    let (at, text) = match find(0, all, &|l| l.starts_with("## [Unreleased]")) {
        None => match find(0, all, &|l| l.starts_with("## ")) {
            Some(release) => (
                release,
                format!("## [Unreleased]\n\n{heading}\n\n{item}\n\n"),
            ),
            None => (
                end_of(0, all),
                format!("\n## [Unreleased]\n\n{heading}\n\n{item}\n"),
            ),
        },
        Some(unreleased) => {
            let first = unreleased + 1;
            let end = find(first, all, &|l| l.starts_with("## ")).unwrap_or(all);
            match find(first, end, &|l| l == heading) {
                None => (end_of(first, end), format!("\n{heading}\n\n{item}\n")),
                Some(at) => {
                    let next = find(at + 1, end, &|l| l.starts_with("### ")).unwrap_or(end);
                    match (at + 1..next).find(|&i| !blank(i)) {
                        Some(newest) => (newest, format!("{item}\n")),
                        None => (at + 1, format!("\n{item}\n")),
                    }
                }
            }
        }
    };

    let mut before = lines[..at].concat();
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    if !before.is_empty() && !before.ends_with('\n') {
        before.push_str(eol);
    }
    format!(
        "{before}{}{}",
        text.replace('\n', eol),
        lines[at..].concat()
    )
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_category_from_labels() {
        assert_eq!(
            ChangeCategory::from_labels(&["feature".to_string()]),
            Some(ChangeCategory::Added)
        );
        assert_eq!(
            ChangeCategory::from_labels(&["bug".to_string()]),
            Some(ChangeCategory::Fixed)
        );
        assert_eq!(
            ChangeCategory::from_labels(&["security".to_string()]),
            Some(ChangeCategory::Security)
        );
    }

    #[test]
    fn test_entry_to_markdown() {
        let entry =
            ChangelogEntry::new(ChangeCategory::Added, "New feature".to_string(), Some(123));
        assert_eq!(entry.to_markdown(), "- New feature (#123)");

        let entry2 = ChangelogEntry::new(ChangeCategory::Fixed, "Bug fix".to_string(), None);
        assert_eq!(entry2.to_markdown(), "- Bug fix");
    }

    #[test]
    fn test_create_changelog() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("CHANGELOG.md");

        create_changelog(&path).unwrap();
        assert!(path.exists());

        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("## [Unreleased]"));
        assert!(content.contains("### Added"));
        assert!(content.contains("### Fixed"));
    }

    #[test]
    fn test_add_to_changelog() {
        let temp = TempDir::new().unwrap();
        let project_path = temp.path().to_path_buf();

        let entry =
            ChangelogEntry::new(ChangeCategory::Added, "Test feature".to_string(), Some(42));

        add_to_changelog(&project_path, entry.clone()).unwrap();

        let changelog_path = project_path.join("CHANGELOG.md");
        assert!(changelog_path.exists());

        let content = fs::read_to_string(&changelog_path).unwrap();
        assert!(content.contains("- Test feature (#42)"));
    }

    #[test]
    fn test_insert_entry() {
        let content = r#"# Changelog

## [Unreleased]

### Added

### Fixed
"#;

        let entry = ChangelogEntry::new(ChangeCategory::Added, "New feature".to_string(), Some(10));

        let result = insert_entry(content, &entry);
        assert!(result.contains("- New feature (#10)"));
    }

    #[test]
    fn test_multiple_entries_same_section() {
        let temp = TempDir::new().unwrap();
        let project_path = temp.path().to_path_buf();

        let entry1 = ChangelogEntry::new(ChangeCategory::Fixed, "Fix bug 1".to_string(), Some(1));
        let entry2 = ChangelogEntry::new(ChangeCategory::Fixed, "Fix bug 2".to_string(), Some(2));

        add_to_changelog(&project_path, entry1).unwrap();
        add_to_changelog(&project_path, entry2).unwrap();

        let content = fs::read_to_string(project_path.join("CHANGELOG.md")).unwrap();
        assert!(content.contains("- Fix bug 1 (#1)"));
        assert!(content.contains("- Fix bug 2 (#2)"));
    }

    /// GH-2726: the entry went to the end of the file when its section was empty or missing.
    #[test]
    fn an_entry_goes_under_unreleased_and_nothing_else_changes() {
        let added = ChangelogEntry::new(ChangeCategory::Added, "New".to_string(), Some(7));
        let old = "## [1.0.0]\n\n### Added\n\n- Old\n";
        for (name, before, after) in [
            (
                "section with entries",
                format!("# C\n\n## [Unreleased]\n\n### Added\n\n- A\n\n{old}"),
                format!("# C\n\n## [Unreleased]\n\n### Added\n\n- New (#7)\n- A\n\n{old}"),
            ),
            (
                "empty section",
                format!("## [Unreleased]\n\n### Added\n\n### Fixed\n\n- B\n\n{old}"),
                format!("## [Unreleased]\n\n### Added\n\n- New (#7)\n\n### Fixed\n\n- B\n\n{old}"),
            ),
            (
                "no such section",
                format!("## [Unreleased]\n\n### Fixed\n\n- B\n\n{old}"),
                format!("## [Unreleased]\n\n### Fixed\n\n- B\n\n### Added\n\n- New (#7)\n\n{old}"),
            ),
            (
                "empty Unreleased",
                format!("## [Unreleased]\n\n{old}"),
                format!("## [Unreleased]\n\n### Added\n\n- New (#7)\n\n{old}"),
            ),
            (
                "no Unreleased",
                format!("# C\n\n{old}"),
                format!("# C\n\n## [Unreleased]\n\n### Added\n\n- New (#7)\n\n{old}"),
            ),
            (
                "no release yet, no last line break",
                "# C".to_string(),
                "# C\n\n## [Unreleased]\n\n### Added\n\n- New (#7)\n".to_string(),
            ),
            (
                "Windows line endings",
                "## [Unreleased]\r\n\r\n### Added\r\n\r\n- A\r\n".to_string(),
                "## [Unreleased]\r\n\r\n### Added\r\n\r\n- New (#7)\r\n- A\r\n".to_string(),
            ),
            (
                "last line without a break stays so",
                "## [Unreleased]\n\n### Added\n\n- A".to_string(),
                "## [Unreleased]\n\n### Added\n\n- New (#7)\n- A".to_string(),
            ),
        ] {
            assert_eq!(insert_entry(&before, &added), after, "{name}");
        }
    }

    #[test]
    fn a_new_changelog_gets_its_first_entry_in_the_right_section() {
        let temp = TempDir::new().expect("a folder");
        let project = temp.path().to_path_buf();
        let entry = ChangelogEntry::new(ChangeCategory::Changed, "First".to_string(), None);
        add_to_changelog(&project, entry).expect("the entry is written");
        let text = fs::read_to_string(project.join("CHANGELOG.md")).expect("a changelog");
        assert!(
            text.contains("### Changed\n\n- First\n\n### Deprecated"),
            "{text}"
        );
        assert!(text.ends_with("### Security\n"), "{text}");
    }
}
