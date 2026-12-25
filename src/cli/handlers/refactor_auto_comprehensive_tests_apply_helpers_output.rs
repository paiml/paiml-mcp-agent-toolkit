    // Apply Refactoring Functions Tests






    // Helper Function Tests





    // Markdown Analysis Tests

    #[tokio::test]
    async fn test_handle_markdown_analysis() {
        let temp_dir = TempDir::new().unwrap();
        let md_file = temp_dir.path().join("README.md");
        std::fs::write(&md_file, "# Title\n\nContent here").unwrap();

        let result = handle_markdown_analysis(&md_file, RefactorAutoOutputFormat::Json).await;
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_markdown_issues_valid() {
        let temp_dir = TempDir::new().unwrap();
        let md_file = temp_dir.path().join("test.md");
        std::fs::write(&md_file, "# Header\n\n```rust\ncode\n```").unwrap();

        let result = analyze_markdown_issues(&md_file, "# Header\n\n```rust\ncode\n```");
        assert!(result.is_ok());
    }

    #[test]
    fn test_analyze_markdown_issues_no_headers() {
        let temp_dir = TempDir::new().unwrap();
        let md_file = temp_dir.path().join("test.md");

        let result = analyze_markdown_issues(&md_file, "No headers here");
        assert!(result.is_ok());
        let issues = result.unwrap();
        assert!(issues.contains(&"Missing proper header structure"));
    }

    #[test]
    fn test_analyze_markdown_issues_unspecified_code_block() {
        let temp_dir = TempDir::new().unwrap();
        let md_file = temp_dir.path().join("test.md");

        let result = analyze_markdown_issues(&md_file, "# Header\n\n```\ncode\n```");
        assert!(result.is_ok());
        let issues = result.unwrap();
        assert!(issues.contains(&"Code blocks without language specification"));
    }

    #[test]
    fn test_create_markdown_refactor_request() {
        let path = Path::new("test.md");
        let issues = vec!["Issue 1", "Issue 2"];
        let content = "# Content";

        let result = create_markdown_refactor_request(path, &issues, content);
        assert!(result.is_object());
        assert_eq!(result["file_type"], "markdown");
    }

    #[test]
    fn test_print_markdown_summary() {
        let request = serde_json::json!({
            "issues": ["Issue 1", "Issue 2"]
        });

        // Should not panic
        print_markdown_summary(&request);
    }

    // Output Function Tests






    // Filter Successful Requests Tests



    // Broken Links Tests

    #[test]
    fn test_has_broken_relative_links_no_links() {
        let temp_dir = TempDir::new().unwrap();
        let md_file = temp_dir.path().join("test.md");

        let result = has_broken_relative_links(&md_file, "No links here");
        assert!(result.is_ok());
        assert!(!result.unwrap());
    }

    #[test]
    fn test_has_broken_relative_links_with_broken_link() {
        let temp_dir = TempDir::new().unwrap();
        let md_file = temp_dir.path().join("test.md");

        let result = has_broken_relative_links(&md_file, "See [docs](../nonexistent.md)");
        assert!(result.is_ok());
        assert!(result.unwrap());
    }

    /// `[x](nope.md)` was not looked at, and `[x](./other.md#part)` was called broken.
    #[test]
    fn test_every_link_to_a_file_is_checked() {
        let temp_dir = TempDir::new().expect("tempdir");
        let md_file = temp_dir.path().join("test.md");
        std::fs::write(temp_dir.path().join("other.md"), "# Part").expect("other.md");
        std::fs::write(temp_dir.path().join("my file.md"), "").expect("my file.md");
        for (content, broken) in [
            ("See [x](nope.md).", true),
            ("See [a](./other.md) and [b](./nope.md).", true),
            ("See [x](./other.md#part), [y](other.md) and [z](https://example.com/a.md).", false),
            ("```rust\ncalls[0](args);\n```\nSee [y](other.md).", false),
            ("```rust\ncalls[0](args);\n```\nSee [x](nope.md).", true),
            ("~~~\ncalls[0](args);\n~~~\nSee `map[k](v)` and [`y`](other.md).", false),
            ("The `map[k](v)` of [`x`](nope.md).", true),
            ("A lone ` and [x](nope.md).", true),
            ("See [y](other.md \"Title\"), [z](/other.md) and [a](<my file.md>).", false),
            ("See [a](my%20file.md#part).", false),
            ("See [x](nope.md \"Title\").", true),
            ("See [x](/nope.md).", true),
        ] {
            let result = has_broken_relative_links(&md_file, content).expect(content);
            assert_eq!(result, broken, "{content}");
        }
    }

    #[test]
    fn test_has_broken_relative_links_with_valid_link() {
        let temp_dir = TempDir::new().unwrap();
        let md_file = temp_dir.path().join("test.md");
        let linked_file = temp_dir.path().join("other.md");
        std::fs::write(&linked_file, "# Other").unwrap();

        let result = has_broken_relative_links(&md_file, "See [other](./other.md)");
        assert!(result.is_ok());
        assert!(!result.unwrap());
    }

