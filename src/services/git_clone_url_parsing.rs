// git_clone_url_parsing.rs — URL parsing, validation, cache keys, and repo size for GitCloner
// Included from git_clone.rs — do NOT add `use` imports or `#!` inner attributes here.

impl GitCloner {

    /// Check the size of a GitHub repository using the GitHub API
    ///
    /// This function queries the GitHub API to get repository metadata
    /// and returns the size in kilobytes.
    ///
    /// # Arguments
    /// * `parsed_url` - A parsed GitHub URL containing owner and repo information
    ///
    /// # Returns
    /// The repository size in kilobytes
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use pmat::services::git_clone::{GitCloner, ParsedGitHubUrl};
    /// # use std::path::PathBuf;
    /// #
    /// # #[tokio::test]
    /// # async fn test_repo_size() -> anyhow::Result<()> {
    /// let git_clone = GitCloner::new(PathBuf::from(".cache"));
    /// let parsed_url = ParsedGitHubUrl {
    ///     owner: "rust-lang".to_string(),
    ///     repo: "rust".to_string(),
    /// };
    ///
    /// let size_kb = git_clone.check_repo_size(&parsed_url).await?;
    /// assert!(size_kb > 0, "Repository should have non-zero size");
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Property Tests
    ///
    /// ```no_run
    /// # use pmat::services::git_clone::{GitCloner, ParsedGitHubUrl};
    /// # use std::path::PathBuf;
    /// #
    /// # #[tokio::test]
    /// # async fn test_repo_size_properties() -> anyhow::Result<()> {
    /// let git_clone = GitCloner::new(PathBuf::from(".cache"));
    ///
    /// // Test with well-known repositories
    /// let repos = vec![
    ///     ("rust-lang", "rust"),
    ///     ("torvalds", "linux"),
    /// ];
    ///
    /// for (owner, repo) in repos {
    ///     let parsed_url = ParsedGitHubUrl {
    ///         owner: owner.to_string(),
    ///         repo: repo.to_string(),
    ///     };
    ///
    ///     let size = git_clone.check_repo_size(&parsed_url).await?;
    ///
    ///     // Properties: Size should be positive and reasonable
    ///     assert!(size > 0, "Size should be positive");
    ///     assert!(size < 10_000_000, "Size should be reasonable (< 10GB)");
    /// }
    /// # Ok(())
    /// # }
    /// ```
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn check_repo_size(&self, parsed_url: &ParsedGitHubUrl) -> Result<u64> {
        use anyhow::anyhow;
        use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, USER_AGENT};

        // Build GitHub API URL
        let api_url = format!(
            "https://api.github.com/repos/{}/{}",
            parsed_url.owner, parsed_url.repo
        );

        // Create HTTP client with headers
        let client = reqwest::Client::new();
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static("pmat-cli"));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github.v3+json"),
        );

        // Add auth token if available
        if let Ok(token) = std::env::var("GITHUB_TOKEN") {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("token {token}"))?,
            );
        }

        // Make API request
        let response = client.get(&api_url).headers(headers).send().await?;

        if !response.status().is_success() {
            return Err(anyhow!(
                "GitHub API request failed with status: {}",
                response.status()
            ));
        }

        // Parse response
        #[derive(serde::Deserialize)]
        struct RepoInfo {
            size: u64, // Size in KB from GitHub API
        }

        let repo_info: RepoInfo = response.json().await?;

        // Return size in KB as received from GitHub API
        Ok(repo_info.size)
    }
}
