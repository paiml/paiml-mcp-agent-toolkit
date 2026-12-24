//! Types and utilities for AI-Powered Automated Refactoring
//!
//! Extracted from refactor_auto_handlers.rs for file health compliance (CB-040).
//! Contains public types and markdown analysis utilities.
#![cfg_attr(coverage_nightly, coverage(off))]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::cli::RefactorAutoOutputFormat;

/// File rewrite plan
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRewritePlan {
    pub file_path: PathBuf,
    pub violations: Vec<ViolationWithContext>,
    pub ast_metadata: AstMetadata,
    pub new_content: String,
}

/// Violation with AST context
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViolationWithContext {
    pub lint_name: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
    pub ast_node_id: Option<String>,
    pub fix_strategy: FixStrategy,
}

/// AST metadata for a file
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AstMetadata {
    pub functions: Vec<FunctionInfo>,
    pub imports: Vec<String>,
    pub structure_hash: String,
}

/// Function information from AST
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub name: String,
    pub start_line: u32,
    pub end_line: u32,
    pub complexity: u32,
    pub is_test: bool,
}

/// Fix strategy for violations
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FixStrategy {
    ExtractFunction,
    SimplifyCondition,
    RemoveDeadCode,
    AddTest,
    ApplySuggestion(String),
}

// ============================================================================
// Markdown Analysis Utilities
// ============================================================================

/// Check if file is a markdown file
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn is_markdown_file(file_path: &Path) -> bool {
    file_path.extension().and_then(|s| s.to_str()) == Some("md")
}

/// Handle markdown file analysis
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_markdown_analysis(
    file_path: &Path,
    format: RefactorAutoOutputFormat,
) -> Result<()> {
    use anyhow::Context;

    crate::status_eprintln!("📝 Detected markdown file - analyzing for quality issues...");

    let content = tokio::fs::read_to_string(file_path)
        .await
        .context("Failed to read markdown file")?;

    let issues = analyze_markdown_issues(file_path, &content)?;
    crate::status_eprintln!("📊 Found {} quality issues in markdown", issues.len());

    let refactor_request = create_markdown_refactor_request(file_path, &issues, &content);
    match format {
        RefactorAutoOutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&refactor_request)?);
        }
        RefactorAutoOutputFormat::Summary | RefactorAutoOutputFormat::Detailed => {
            print_markdown_summary(&refactor_request);
        }
    }

    Ok(())
}

/// Analyze markdown content for issues
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn analyze_markdown_issues(file_path: &Path, content: &str) -> Result<Vec<&'static str>> {
    let mut issues = Vec::new();

    if !has_proper_headers(content) {
        issues.push("Missing proper header structure");
    }

    if has_unspecified_code_blocks(content) {
        issues.push("Code blocks without language specification");
    }

    if has_broken_relative_links(file_path, content)? {
        issues.push("Contains broken relative links");
    }

    Ok(issues)
}

/// Check if content has proper header structure
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn has_proper_headers(content: &str) -> bool {
    content.contains("# ") || content.contains("## ")
}

/// Check if content has code blocks without language specification
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn has_unspecified_code_blocks(content: &str) -> bool {
    // Every second fence closes a block and has no language.
    content
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("```"))
        .step_by(2)
        .any(|language| language.trim().is_empty())
}

/// Check if content links to a file that does not exist. This looked only at the first link of
/// a line, and only when it began with `./` or `../`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn has_broken_relative_links(file_path: &Path, content: &str) -> Result<bool> {
    use crate::services::doc_validator::{extract_links, LinkType};
    let file = std::path::absolute(file_path)?;
    let folder = file.parent().unwrap_or(&file);
    // `calls[0](args)` in code is no link.
    let mut code = false;
    let is_text = |line: &&str| {
        let line = line.trim_start();
        let fence = line.starts_with("```") || line.starts_with("~~~");
        code ^= fence;
        !code && !fence
    };
    let text = content.lines().filter(is_text).map(without_inline_code);
    let text = text.collect::<Vec<_>>().join("\n");
    Ok(extract_links(&text, file_path)
        .iter()
        .filter(|link| link.link_type == LinkType::Internal)
        .any(|link| !link_target_exists(folder, &link.target)))
}

/// The line without what stands between two backticks.
fn without_inline_code(line: &str) -> String {
    let parts: Vec<&str> = line.split('`').collect();
    let text = parts
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 2 == 0 || i + 1 == parts.len());
    text.map(|(_, part)| *part).collect::<Vec<_>>().join("`")
}

/// `target` is all that stands in the parentheses: `a.md#part`, `a.md "Title"`, `<a b.md>`.
fn link_target_exists(folder: &Path, target: &str) -> bool {
    let target = target.trim();
    let path = match target.strip_prefix('<') {
        Some(rest) => rest.split('>').next(),
        None => target.split_whitespace().next(),
    };
    let path = path.and_then(|path| path.split(['#', '?']).next());
    let path = path.unwrap_or_default().replace("%20", " ");
    match path.strip_prefix('/') {
        // From the top of the repository, as GitHub reads it.
        Some(path) => folder.ancestors().any(|top| top.join(path).exists()),
        None => folder.join(path).exists(),
    }
}

/// Extract link path from markdown line
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn extract_link_path(line: &str) -> Option<&str> {
    line.split("](").nth(1).and_then(|s| s.split(')').next())
}

/// Create markdown refactor request
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn create_markdown_refactor_request(
    file_path: &Path,
    issues: &[&str],
    content: &str,
) -> serde_json::Value {
    serde_json::json!({
        "file_path": file_path,
        "file_type": "markdown",
        "issues": issues,
        "content": content,
        "instructions": "Analyze and fix this markdown file. Ensure proper formatting, clear structure, accurate technical details, and working links.",
    })
}

/// Print markdown analysis summary
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn print_markdown_summary(refactor_request: &serde_json::Value) {
    let issues = refactor_request["issues"].as_array();
    let issues: Vec<&str> = issues
        .into_iter()
        .flatten()
        .filter_map(|i| i.as_str())
        .collect();
    if issues.is_empty() {
        println!("No issue found (checked: headers, languages of code blocks, links to files)");
    }
    for issue in issues {
        println!("⚠️  {issue}");
    }
}

// ============================================================================
// Quality Metrics (extracted for file health compliance)
// ============================================================================

/// Quality metrics tracking
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QualityMetrics {
    pub total_violations: usize,
    pub coverage_percent: f64,
    pub max_complexity: u32,
    pub satd_count: usize,
    pub files_with_issues: usize,
    pub total_files: usize,
    pub functions_with_high_complexity: usize,
    pub total_functions: usize,
}

/// Refactor progress tracking with percentage completion
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RefactorProgress {
    pub overall_completion_percent: f64,
    pub lint_completion_percent: f64,
    pub complexity_completion_percent: f64,
    pub satd_completion_percent: f64,
    pub coverage_completion_percent: f64,
    pub files_completed: usize,
    pub files_remaining: usize,
    pub estimated_time_remaining_minutes: u32,
    pub quality_gates_passed: Vec<String>,
    pub quality_gates_remaining: Vec<String>,
    pub current_phase: RefactorPhase,
}

/// Current phase of refactoring
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub enum RefactorPhase {
    #[default]
    Initialization,
    LintFixes,
    BuildFixes,
    ComplexityReduction,
    SatdCleanup,
    CoverageDriven,
    QualityValidation,
    Complete,
}
