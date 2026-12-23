
    // ========== passes_file_filters Tests ==========

    #[test]
    fn test_passes_file_filters_size_exceeded() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("large.txt");
        std::fs::write(&file_path, vec![0u8; 2000]).unwrap();
        let metadata = std::fs::metadata(&file_path).unwrap();
        let now = SystemTime::now();

        // Max size is 1000 bytes, file is 2000
        assert!(!passes_file_filters(&metadata, 0, 1000, &now));
    }

    #[test]
    fn test_passes_file_filters_size_within_limit() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("small.txt");
        std::fs::write(&file_path, vec![0u8; 500]).unwrap();
        let metadata = std::fs::metadata(&file_path).unwrap();
        let now = SystemTime::now();

        // Max size is 1000 bytes, file is 500
        assert!(passes_file_filters(&metadata, 0, 1000, &now));
    }

    #[test]
    fn test_passes_file_filters_too_new() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("new.txt");
        std::fs::write(&file_path, "test").unwrap();
        let metadata = std::fs::metadata(&file_path).unwrap();
        let now = SystemTime::now();

        // File is brand new (0 days old), but min age is 7 days
        assert!(!passes_file_filters(&metadata, 7, u64::MAX, &now));
    }

    #[test]
    fn test_passes_file_filters_old_enough() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("old.txt");
        std::fs::write(&file_path, "test").unwrap();
        let metadata = std::fs::metadata(&file_path).unwrap();
        let now = SystemTime::now();

        // Min age is 0 days
        assert!(passes_file_filters(&metadata, 0, u64::MAX, &now));
    }

    // ========== calculate_age_days Tests ==========

    #[test]
    fn test_calculate_age_days_recent() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("recent.txt");
        std::fs::write(&file_path, "test").unwrap();
        let metadata = std::fs::metadata(&file_path).unwrap();
        let now = SystemTime::now();

        let age = calculate_age_days(&metadata, &now);
        assert_eq!(age, 0);
    }

    #[test]
    fn test_calculate_age_days_with_offset() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.txt");
        std::fs::write(&file_path, "test").unwrap();
        let metadata = std::fs::metadata(&file_path).unwrap();

        // Simulate 3 days from now
        let now = SystemTime::now() + Duration::from_secs(3 * 86400);
        let age = calculate_age_days(&metadata, &now);
        assert_eq!(age, 3);
    }

    // ========== summarize Tests ==========

    #[test]
    fn test_summarize_nothing() {
        let summary = summarize(100, &[]);

        assert_eq!(summary.total_files_scanned, 100);
        assert_eq!(summary.cruft_files_found, 0);
        assert_eq!(summary.total_size_bytes, 0);
        assert!(summary.files_by_category.is_empty());
        assert_eq!(summary.oldest_file_days, 0);
        assert_eq!(summary.newest_file_days, 0);
    }

    #[test]
    fn test_summarize_adds_up_each_category() {
        let file = |category, size_bytes, age_days| CruftFile {
            path: PathBuf::from("/tmp/a.txt"),
            category,
            size_bytes,
            modified: SystemTime::now(),
            age_days,
            reason: "test".to_string(),
            pattern_matched: "*.txt".to_string(),
        };
        let summary = summarize(
            50,
            &[
                file(FileCategory::TemporaryScript, 1024, 10),
                file(FileCategory::TemporaryScript, 512, 3),
                file(FileCategory::BuildArtifact, 2048, 7),
            ],
        );

        assert_eq!(summary.total_files_scanned, 50);
        assert_eq!(summary.cruft_files_found, 3);
        assert_eq!(summary.total_size_bytes, 3584);
        assert_eq!(summary.files_by_category.get("Temporary Script"), Some(&2));
        assert_eq!(summary.size_by_category.get("Temporary Script"), Some(&1536));
        assert_eq!(summary.files_by_category.get("Build Artifact"), Some(&1));
        assert_eq!(summary.size_by_category.get("Build Artifact"), Some(&2048));
        assert_eq!(summary.oldest_file_days, 10);
        assert_eq!(summary.newest_file_days, 3);
    }
