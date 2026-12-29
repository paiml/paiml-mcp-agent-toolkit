    // Time-to-Interaction Tests (G1) - Additional edge cases

    #[tokio::test]
    async fn test_time_to_interaction_demos_dir() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        // Use "demos" instead of "examples"
        fs::create_dir_all(repo_path.join("demos")).expect("Mkdir failed");
        fs::write(repo_path.join("demos/basic.rs"), "fn main() {}").expect("Write failed");

        let scorer = DemoScorer::new();
        let result = scorer
            .score_time_to_interaction(repo_path)
            .await
            .expect("Scoring failed");

        assert!(result.score >= 1.0, "Should detect demos/ directory");
        assert!(result.findings.iter().any(|f| f.message.contains("demos")));
    }

    #[tokio::test]
    async fn test_time_to_interaction_samples_dir() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        // Use "samples" directory
        fs::create_dir_all(repo_path.join("samples")).expect("Mkdir failed");
        fs::write(repo_path.join("samples/sample.rs"), "fn main() {}").expect("Write failed");

        let scorer = DemoScorer::new();
        let result = scorer
            .score_time_to_interaction(repo_path)
            .await
            .expect("Scoring failed");

        assert!(result.score >= 1.0, "Should detect samples/ directory");
    }

    async fn check_time_to_interaction(content: &str, limit: f64, message: &str) {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        fs::write(
            repo_path.join("README.md"),
            content,
        )
        .expect("Write failed");

        let scorer = DemoScorer::new();
        let result = scorer
            .score_time_to_interaction(repo_path)
            .await
            .expect("Scoring failed");

        assert!(result.score >= limit, "{message}");
    }

    #[tokio::test]
    async fn test_time_to_interaction_getting_started_section() {
        check_time_to_interaction("# Project\n\n## Getting Started\n\nFollow these steps...", 1.0, "Should detect Getting Started section").await;
    }

    #[tokio::test]
    async fn test_time_to_interaction_try_it_now_section() {
        check_time_to_interaction("# Project\n\n## Try It Now\n\n```bash\nnpx my-tool\n```", 1.0, "Should detect Try It Now section").await;
    }

    #[tokio::test]
    async fn test_time_to_interaction_tldr_section() {
        check_time_to_interaction("# Project\n\n## TLDR\n\n```bash\ncargo install my-tool\n```", 2.0, "Should detect TLDR section with one-liner").await;
    }

    #[tokio::test]
    async fn test_time_to_interaction_5_minute_guide() {
        check_time_to_interaction("# Project\n\n## 5-Minute Guide\n\nGet started quickly...", 1.0, "Should detect 5-minute guide").await;
    }

    #[tokio::test]
    async fn test_time_to_interaction_one_liner_commands() {
        check_time_to_interaction("# Project\n\n```bash\npip install myproject\n```", 1.0, "Should detect pip install one-liner").await;
    }

    #[tokio::test]
    async fn test_time_to_interaction_npm_install() {
        check_time_to_interaction("# Project\n\n```bash\nnpm install my-package\n```", 1.0, "Should detect npm install one-liner").await;
    }

    #[tokio::test]
    async fn test_time_to_interaction_npx_command() {
        check_time_to_interaction("# Project\n\n```sh\nnpx create-my-app\n```", 1.0, "Should detect npx one-liner").await;
    }

    #[tokio::test]
    async fn test_time_to_interaction_no_examples_warning() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        // Only a minimal README with no quick-start
        fs::write(
            repo_path.join("README.md"),
            "# Project\n\nA simple project.",
        )
        .expect("Write failed");

        let scorer = DemoScorer::new();
        let result = scorer
            .score_time_to_interaction(repo_path)
            .await
            .expect("Scoring failed");

        assert!(result
            .findings
            .iter()
            .any(|f| f.message.contains("No examples/")));
    }

    #[tokio::test]
    async fn test_time_to_interaction_capped_at_max() {
        let temp_dir = create_temp_repo();
        let repo_path = temp_dir.path();

        // Create all possible bonuses
        fs::create_dir_all(repo_path.join("examples")).expect("Mkdir failed");
        fs::write(repo_path.join("examples/demo.rs"), "fn main() {}").expect("Write failed");
        fs::write(
            repo_path.join("README.md"),
            r#"# Project

## Quick Start

```bash
cargo install myproject
```

## Getting Started

More content...
"#,
        )
        .expect("Write failed");

        let scorer = DemoScorer::new();
        let result = scorer
            .score_time_to_interaction(repo_path)
            .await
            .expect("Scoring failed");

        assert!(result.score <= 3.0, "Score should be capped at 3.0");
        assert_eq!(result.max_score, 3.0);
    }
