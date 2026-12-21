/// Analyze Technical Debt Grading (TDG) scores using the new TDG implementation
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn analyze_tdg(
    paths: &[PathBuf],
    threshold: Option<f64>,
    top_files: Option<usize>,
    include_components: Option<bool>,
    with_git_context: Option<bool>, // Sprint 65: Git-commit correlation
) -> Result<Value> {
    use crate::tdg::TdgAnalyzer;

    if paths.is_empty() {
        return Err(anyhow::anyhow!("At least one path must be provided"));
    }

    let mut analyzer = TdgAnalyzer::new()?;
    let _threshold = threshold.unwrap_or(1.5);
    let _top_files = top_files.unwrap_or(10);
    let _include_components = include_components.unwrap_or(false);

    // Sprint 65: Extract git context if requested
    if with_git_context.unwrap_or(false) && !paths.is_empty() {
        let git_context = crate::models::git_context::GitContext::try_from_current_dir(&paths[0]);
        analyzer.set_git_context(git_context);
    }

    if paths.len() == 1 {
        analyze_single_tdg_path(&analyzer, &paths[0]).await
    } else {
        analyze_multiple_tdg_paths(&analyzer, paths).await
    }
}

async fn analyze_single_tdg_path(analyzer: &crate::tdg::TdgAnalyzer, path: &Path) -> Result<Value> {
    // Sprint 65: Get git context from analyzer for output
    let git_context = analyzer.get_git_context();

    if PathValidator::ensure_directory(path).is_ok() {
        let project_score = analyzer.analyze_project(path).await?;
        Ok(json!({
            "status": "completed",
            "message": "TDG project analysis completed",
            "result_type": "project",
            "results": {
                // GH #704: null (never 0.0/"F") when no file was analysed,
                // with the unmeasured fields named in `not_measured`.
                "average_score": project_score.average_score,
                "average_grade": project_score.average_grade,
                "not_measured": project_score.not_measured,
                "total_files": project_score.total_files,
                "language_distribution": project_score.language_distribution,
                "files": project_score.files
            },
            "git_context": git_context.map(|git| json!({
                "commit_sha": git.commit_sha,
                "commit_sha_short": git.commit_sha_short,
                "branch": git.branch,
                "author_name": git.author_name,
                "author_email": git.author_email,
                "commit_timestamp": git.commit_timestamp.to_rfc3339(),
                "commit_message": git.commit_message,
                "tags": git.tags,
                "is_clean": git.is_clean,
                "uncommitted_files": git.uncommitted_files,
            }))
        }))
    } else {
        let score = analyzer.analyze_file(path).await?;
        Ok(json!({
            "status": "completed",
            "message": "TDG file analysis completed",
            "result_type": "file",
            "results": score,
            "git_context": git_context.map(|git| json!({
                "commit_sha": git.commit_sha,
                "commit_sha_short": git.commit_sha_short,
                "branch": git.branch,
                "author_name": git.author_name,
                "author_email": git.author_email,
                "commit_timestamp": git.commit_timestamp.to_rfc3339(),
                "commit_message": git.commit_message,
                "tags": git.tags,
                "is_clean": git.is_clean,
                "uncommitted_files": git.uncommitted_files,
            }))
        }))
    }
}

async fn analyze_multiple_tdg_paths(
    analyzer: &crate::tdg::TdgAnalyzer,
    paths: &[PathBuf],
) -> Result<Value> {
    use crate::tdg::ProjectScore;
    let mut all_scores = Vec::new();

    // Sprint 65: Get git context from analyzer for output
    let git_context = analyzer.get_git_context();

    for path in paths {
        if PathValidator::ensure_directory(path).is_ok() {
            let project_score = analyzer.analyze_project(path).await?;
            all_scores.extend(project_score.files);
        } else {
            let score = analyzer.analyze_file(path).await?;
            all_scores.push(score);
        }
    }

    let aggregated = ProjectScore::aggregate(all_scores);
    Ok(json!({
        "status": "completed",
        "message": "TDG multi-path analysis completed",
        "result_type": "multi_path",
        "results": {
            // GH #704: see `analyze_tdg_project` — unmeasured is null, not 0.0/"F".
            "average_score": aggregated.average_score,
            "average_grade": aggregated.average_grade,
            "not_measured": aggregated.not_measured,
            "total_files": aggregated.total_files,
            "language_distribution": aggregated.language_distribution,
            "files": aggregated.files
        },
        "git_context": git_context.map(|git| json!({
            "commit_sha": git.commit_sha,
            "commit_sha_short": git.commit_sha_short,
            "branch": git.branch,
            "author_name": git.author_name,
            "author_email": git.author_email,
            "commit_timestamp": git.commit_timestamp.to_rfc3339(),
            "commit_message": git.commit_message,
            "tags": git.tags,
            "is_clean": git.is_clean,
            "uncommitted_files": git.uncommitted_files,
        }))
    }))
}

/// Compare TDG scores between two files or directories
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn compare_tdg(
    path1: &Path,
    path2: &Path,
    with_git_context: Option<bool>, // Sprint 65: Git-commit correlation
) -> Result<Value> {
    use crate::tdg::TdgAnalyzer;

    let mut analyzer = TdgAnalyzer::new()?;

    // Sprint 65: Extract git context if requested (uses first path as reference)
    if with_git_context.unwrap_or(false) {
        let git_context = crate::models::git_context::GitContext::try_from_current_dir(path1);
        analyzer.set_git_context(git_context.clone());
    }

    let comparison = analyzer.compare(path1, path2).await?;
    let git_context = analyzer.get_git_context();

    Ok(json!({
        "status": "completed",
        "message": "TDG comparison completed",
        "result_type": "comparison",
        "results": comparison,
        "git_context": git_context.map(|git| json!({
            "commit_sha": git.commit_sha,
            "commit_sha_short": git.commit_sha_short,
            "branch": git.branch,
            "author_name": git.author_name,
            "author_email": git.author_email,
            "commit_timestamp": git.commit_timestamp.to_rfc3339(),
            "commit_message": git.commit_message,
            "tags": git.tags,
            "is_clean": git.is_clean,
            "uncommitted_files": git.uncommitted_files,
        }))
    }))
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tdg_tools_analysis_wave2_tests {
    use super::*;

    #[tokio::test]
    async fn test_analyze_tdg_empty_single_project_multi_and_compare() {
        // Empty paths must fail
        let empty = analyze_tdg(&[], None, None, None, None).await;
        assert!(empty.is_err());

        let dir = tempfile::tempdir().expect("tempdir");
        let f1 = dir.path().join("a.rs");
        let f2 = dir.path().join("b.rs");
        std::fs::write(&f1, "pub fn alpha(x: i32) -> i32 { x + 1 }\n").expect("write a.rs");
        std::fs::write(
            &f2,
            "pub fn beta(x: i32) -> i32 { if x > 0 { x * 2 } else { -x } }\n",
        )
        .expect("write b.rs");

        // Single file
        let single_file = analyze_tdg(
            std::slice::from_ref(&f1),
            Some(1.5),
            Some(5),
            Some(true),
            Some(true),
        )
            .await
            .expect("single file tdg");
        assert_eq!(single_file["result_type"], "file");
        assert_eq!(single_file["status"], "completed");

        // Single directory (project)
        let single_dir = analyze_tdg(&[dir.path().to_path_buf()], None, None, None, Some(false))
            .await
            .expect("project tdg");
        assert_eq!(single_dir["result_type"], "project");
        assert!(single_dir["results"]["total_files"].as_u64().unwrap_or(0) >= 2);

        // Multiple paths (file + dir)
        let multi = analyze_tdg(&[f1.clone(), dir.path().to_path_buf()], None, None, None, None)
            .await
            .expect("multi-path tdg");
        assert_eq!(multi["result_type"], "multi_path");

        // Compare two files
        let cmp = compare_tdg(&f1, &f2, Some(true))
            .await
            .expect("compare tdg");
        assert_eq!(cmp["result_type"], "comparison");
        assert_eq!(cmp["status"], "completed");
    }
}
