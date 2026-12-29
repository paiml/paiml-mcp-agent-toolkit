#![cfg_attr(coverage_nightly, coverage(off))]

use super::*;
use crate::test_support::write_file as create_file;
use tempfile::TempDir;

fn create_temp_repo() -> TempDir {
    let temp_dir = TempDir::new().unwrap();
    std::process::Command::new("git")
        .args(["init"])
        .current_dir(temp_dir.path())
        .output()
        .expect("Failed to initialize git repo");
    temp_dir
}

// =========================================================================
// Default and Trait Implementation Tests
// =========================================================================

// =========================================================================
// matches_pattern Helper Function Tests
// =========================================================================

#[test]
fn test_matches_pattern_directory_trailing_slash() {
    assert!(matches_pattern("/path/to/target/debug/", "target/"));
    assert!(matches_pattern(
        "/home/user/project/node_modules/package",
        "node_modules/"
    ));
    assert!(!matches_pattern("/path/to/targetfoo/", "target/"));
}

#[test]
fn test_matches_pattern_wildcard_extension() {
    assert!(matches_pattern("/path/to/file.tmp", "*.tmp"));
    assert!(matches_pattern("/path/to/backup.bak", "*.bak"));
    assert!(matches_pattern("file.swp", "*.swp"));
    assert!(!matches_pattern("/path/to/file.txt", "*.tmp"));
}

#[test]
fn test_matches_pattern_exact_filename() {
    assert!(matches_pattern("/path/to/.DS_Store", ".DS_Store"));
    assert!(matches_pattern("/home/Thumbs.db", "Thumbs.db"));
    assert!(matches_pattern("/project/desktop.ini", "desktop.ini"));
}

#[test]
fn test_matches_pattern_substring_match() {
    assert!(matches_pattern(
        "/path/__pycache__/module.pyc",
        "__pycache__"
    ));
    assert!(matches_pattern("/home/.cache/data", ".cache"));
}

// =========================================================================
// Cruft Files (C1) Tests - Additional Edge Cases
// =========================================================================

async fn check_cruft(text: &str, content: &str, text_2: &str, content_2: &str, message: &str) {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    create_file(repo_path, text, content);
    create_file(repo_path, text_2, content_2);

    let scorer = HygieneScorer::new();
    let result = scorer.score_cruft(repo_path).await.unwrap();

    assert!(result.score < 5.0, "{message}");
}

#[tokio::test]
async fn test_cruft_pyc_files() {
    // .pyc files are cruft
    check_cruft(
        "module.pyc",
        "binary content",
        "src/main.py",
        "print('hello')",
        "Should penalize .pyc files",
    )
    .await;
}

#[tokio::test]
async fn test_cruft_swap_files() {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    create_file(repo_path, "file.swp", "swap content");
    create_file(repo_path, "other.swo", "swap content");
    create_file(repo_path, "src/main.rs", "fn main() {}");

    let scorer = HygieneScorer::new();
    let result = scorer.score_cruft(repo_path).await.unwrap();

    assert!(result.score < 5.0, "Should penalize swap files");
}

#[tokio::test]
async fn test_cruft_backup_tilde_files() {
    check_cruft(
        "file.txt~",
        "backup content",
        "src/main.rs",
        "fn main() {}",
        "Should penalize backup tilde files",
    )
    .await;
}

#[tokio::test]
async fn test_cruft_orig_files() {
    check_cruft(
        "file.orig",
        "original content",
        "src/main.rs",
        "fn main() {}",
        "Should penalize .orig files",
    )
    .await;
}

#[tokio::test]
async fn test_cruft_ds_store_file() {
    check_cruft(
        ".DS_Store",
        "binary",
        "src/main.rs",
        "fn main() {}",
        "Should penalize .DS_Store",
    )
    .await;
}

#[tokio::test]
async fn test_cruft_thumbs_db() {
    check_cruft(
        "Thumbs.db",
        "binary",
        "src/main.rs",
        "fn main() {}",
        "Should penalize Thumbs.db",
    )
    .await;
}

#[tokio::test]
async fn test_cruft_desktop_ini() {
    check_cruft(
        "desktop.ini",
        "[Desktop]",
        "src/main.rs",
        "fn main() {}",
        "Should penalize desktop.ini",
    )
    .await;
}

#[tokio::test]
async fn test_cruft_max_deduction() {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    // Create 20 cruft files (should max out at 5 points deduction)
    for i in 0..20 {
        create_file(repo_path, &format!("file{}.tmp", i), "temp");
    }

    let scorer = HygieneScorer::new();
    let result = scorer.score_cruft(repo_path).await.unwrap();

    // Score should be 0 (maxed out) but never negative
    assert_eq!(result.score, 0.0, "Score should bottom out at 0");
}

#[tokio::test]
async fn test_cruft_findings_limited_to_10() {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    // Create 15 cruft files
    for i in 0..15 {
        create_file(repo_path, &format!("cruft{}.tmp", i), "temp");
    }

    let scorer = HygieneScorer::new();
    let result = scorer.score_cruft(repo_path).await.unwrap();

    // Should only report first 10 findings
    let cruft_findings = result
        .findings
        .iter()
        .filter(|f| f.message.contains("Cruft file found"))
        .count();
    assert!(cruft_findings <= 10, "Should limit findings to 10");
}

// =========================================================================
// Team-Specific Files (C2) Tests - Additional Edge Cases
// =========================================================================

#[tokio::test]
async fn test_team_files_vs_code() {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    create_file(
        repo_path,
        ".vscode/settings.json",
        r#"{"editor.tabSize": 4}"#,
    );
    create_file(repo_path, "src/main.rs", "fn main() {}");

    let scorer = HygieneScorer::new();
    let result = scorer.score_team_files(repo_path).await.unwrap();

    assert!(result.score < 5.0, "Should penalize .vscode directory");
}

async fn check_team_files_2(
    text: &str,
    content: &str,
    text_2: &str,
    content_2: &str,
    message: &str,
) {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    create_file(repo_path, text, content);
    create_file(repo_path, text_2, content_2);
    create_file(repo_path, "src/main.rs", "fn main() {}");

    let scorer = HygieneScorer::new();
    let result = scorer.score_team_files(repo_path).await.unwrap();

    assert!(result.score < 5.0, "{message}");
}

#[tokio::test]
async fn test_team_files_idea() {
    check_team_files_2(
        ".idea/workspace.xml",
        "<xml/>",
        ".idea/modules.xml",
        "<xml/>",
        "Should penalize .idea directory",
    )
    .await;
}

async fn check_team_files(text: &str, content: &str, message: &str) {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    create_file(repo_path, text, content);
    create_file(repo_path, "src/main.rs", "fn main() {}");

    let scorer = HygieneScorer::new();
    let result = scorer.score_team_files(repo_path).await.unwrap();

    assert!(result.score < 5.0, "{message}");
}

#[tokio::test]
async fn test_team_files_visual_studio() {
    check_team_files(".vs/config.json", "{}", "Should penalize .vs directory").await;
}

#[tokio::test]
async fn test_team_files_iml() {
    check_team_files("project.iml", "<module/>", "Should penalize .iml files").await;
}

#[tokio::test]
async fn test_team_files_eclipse() {
    check_team_files_2(
        ".project",
        "<project/>",
        ".classpath",
        "<classpath/>",
        "Should penalize Eclipse files",
    )
    .await;
}

#[tokio::test]
async fn test_team_files_settings_dir() {
    check_team_files(
        ".settings/prefs.xml",
        "<xml/>",
        "Should penalize .settings directory",
    )
    .await;
}

#[tokio::test]
async fn test_team_files_fleet() {
    check_team_files(
        ".fleet/settings.json",
        "{}",
        "Should penalize .fleet directory",
    )
    .await;
}

#[tokio::test]
async fn test_team_files_sublime() {
    check_team_files_2(
        "project.sublime-project",
        "{}",
        "project.sublime-workspace",
        "{}",
        "Should penalize Sublime files",
    )
    .await;
}

#[tokio::test]
async fn test_team_files_atom() {
    check_team_files(".atom/config.cson", "{}", "Should penalize .atom directory").await;
}

#[tokio::test]
async fn test_team_files_max_deduction() {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    // Create many team files (should max at 5 points)
    for i in 0..10 {
        create_file(repo_path, &format!("project{}.iml", i), "<module/>");
    }

    let scorer = HygieneScorer::new();
    let result = scorer.score_team_files(repo_path).await.unwrap();

    assert_eq!(result.score, 0.0, "Score should bottom out at 0");
}

#[tokio::test]
async fn test_team_files_findings_limited_to_10() {
    let temp_dir = create_temp_repo();
    let repo_path = temp_dir.path();

    for i in 0..15 {
        create_file(repo_path, &format!("mod{}.iml", i), "<module/>");
    }

    let scorer = HygieneScorer::new();
    let result = scorer.score_team_files(repo_path).await.unwrap();

    let team_findings = result
        .findings
        .iter()
        .filter(|f| f.message.contains("Team-specific file"))
        .count();
    assert!(team_findings <= 10, "Should limit findings to 10");
}

// =========================================================================
// Default and Trait Implementation Tests
// =========================================================================

#[test]
fn test_hygiene_scorer_default() {
    let scorer = HygieneScorer;
    assert_eq!(scorer.max_score(), 15.0);
}

#[test]
fn test_hygiene_scorer_new() {
    let scorer = HygieneScorer::new();
    assert_eq!(scorer.max_score(), 15.0);
}
