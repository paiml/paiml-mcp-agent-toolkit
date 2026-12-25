// GitHub issue integration and special mode handling for refactor-auto
//
// Contains: handle_special_modes, process_github_issue, parse_github_issue_url,
// fetch_github_issue_content, extract_target_files_from_issue.
// Split from setup_analysis.rs for file health compliance (CB-040).





/// Fallback when http-client feature is disabled
#[cfg(not(feature = "http-client"))]
async fn fetch_github_issue_content(_issue_ref: &GitHubIssueRef) -> Result<GitHubIssueContent> {
    anyhow::bail!("GitHub issue fetching requires the http-client feature")
}

