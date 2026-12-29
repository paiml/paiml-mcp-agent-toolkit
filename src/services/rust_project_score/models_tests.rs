// ============================================================================
// ScoringMode tests
// ============================================================================

#[test]
fn test_scoring_mode_default() {
    let mode = ScoringMode::default();
    assert_eq!(mode, ScoringMode::Fast);
}

#[test]
fn test_scoring_mode_is_full() {
    assert!(!ScoringMode::Quick.is_full());
    assert!(!ScoringMode::Fast.is_full());
    assert!(ScoringMode::Full.is_full());
}

#[test]
fn test_scoring_mode_display() {
    assert_eq!(format!("{}", ScoringMode::Quick), "Quick (<10s)");
    assert_eq!(format!("{}", ScoringMode::Fast), "Fast (<60s)");
    assert_eq!(format!("{}", ScoringMode::Full), "Full (<5m)");
}

// ============================================================================
// FileCache tests
// ============================================================================

#[test]
fn test_file_cache_new() {
    let cache = FileCache::new();
    let (files, bytes) = cache.stats();
    assert_eq!(files, 0);
    assert_eq!(bytes, 0);
}

#[test]
fn test_file_cache_default() {
    let cache = FileCache::default();
    let (files, _) = cache.stats();
    assert_eq!(files, 0);
}

#[test]
fn test_file_cache_insert_and_get() {
    let mut cache = FileCache::new();
    let path = PathBuf::from("/test/file.rs");
    let content = "fn main() {}".to_string();

    cache.insert(path.clone(), content.clone());

    let retrieved = cache.get(&path);
    assert_eq!(retrieved, Some(&content));
}

#[test]
fn test_file_cache_get_nonexistent() {
    let cache = FileCache::new();
    assert!(cache.get(&PathBuf::from("/nonexistent")).is_none());
}

fn check_cache_stats(text: &str, text_2: &str, text_3: &str, text_4: &str, expected_bytes: usize) {
    let mut cache = FileCache::new();
    cache.insert(PathBuf::from(text), text_2.to_string());
    cache.insert(PathBuf::from(text_3), text_4.to_string());

    let (files, bytes) = cache.stats();
    assert_eq!(files, 2);
    assert_eq!(bytes, expected_bytes);
}

#[test]
fn test_file_cache_stats() {
    // "hello" (5) + "world!" (6)
    check_cache_stats("/a.rs", "hello", "/b.rs", "world!", 11);
}

#[test]
fn test_scorer_cache_stats() {
    // "content1" + "content2"
    check_cache_stats("/test/file1.rs", "content1", "/test/file2.rs", "content2", 16);
}

#[test]
fn test_file_cache_iter() {
    let mut cache = FileCache::new();
    cache.insert(PathBuf::from("/a.rs"), "a".to_string());
    cache.insert(PathBuf::from("/b.rs"), "b".to_string());

    let items: Vec<_> = cache.iter().collect();
    assert_eq!(items.len(), 2);
}

#[test]
fn test_file_cache_get_rust_files_in_dir() {
    let mut cache = FileCache::new();
    cache.insert(PathBuf::from("/src/main.rs"), "main".to_string());
    cache.insert(PathBuf::from("/src/lib.rs"), "lib".to_string());
    cache.insert(PathBuf::from("/tests/test.rs"), "test".to_string());

    let src_files = cache.get_rust_files_in_dir(&PathBuf::from("/src"));
    assert_eq!(src_files.len(), 2);
}

#[test]
fn test_file_cache_populate_empty_dir() {
    let temp = TempDir::new().unwrap();
    let cache = FileCache::populate(temp.path()).unwrap();
    let (files, _) = cache.stats();
    assert_eq!(files, 0);
}

fn check_file_cache_populate_with(file: &str, content: &str) {
    let temp = TempDir::new().unwrap();
    std::fs::write(temp.path().join(file), content).unwrap();

    let cache = FileCache::populate(temp.path()).unwrap();
    assert!(cache.get(&temp.path().join(file)).is_some());
}

#[test]
fn test_file_cache_populate_with_cargo_toml() {
    check_file_cache_populate_with("Cargo.toml", "[package]");
}

#[test]
fn test_file_cache_populate_with_readme() {
    check_file_cache_populate_with("README.md", "# Project");
}

#[test]
fn test_file_cache_populate_with_src() {
    let temp = TempDir::new().unwrap();
    let src_dir = temp.path().join("src");
    std::fs::create_dir(&src_dir).unwrap();
    std::fs::write(src_dir.join("main.rs"), "fn main() {}").unwrap();

    let cache = FileCache::populate(temp.path()).unwrap();
    let src_files = cache.get_rust_files_in_dir(&src_dir);
    assert_eq!(src_files.len(), 1);
}

// ============================================================================
// Grade tests
// ============================================================================

// PMAT-454: Tests now verify NORMALIZED grading (0-100%)
// Raw score 95/106 = 89.6% -> A (not A+)
// Raw score 100/106 = 94.3% -> A (not A+)

#[test]
fn test_grade_from_score_a_plus() {
    // A+ requires 95%+ normalized
    assert_eq!(Grade::from_score(100.7, 106.0), Grade::APlus); // 95%
    assert_eq!(Grade::from_score(106.0, 106.0), Grade::APlus); // 100%
    // Perfect score on 100-point scale
    assert_eq!(Grade::from_score(95.0, 100.0), Grade::APlus);
    assert_eq!(Grade::from_score(100.0, 100.0), Grade::APlus);
}

#[test]
fn test_grade_from_score_a() {
    // A requires 90-94% normalized
    assert_eq!(Grade::from_score(95.4, 106.0), Grade::A); // 90%
    assert_eq!(Grade::from_score(99.6, 106.0), Grade::A); // 94%
    assert_eq!(Grade::from_score(90.0, 100.0), Grade::A);
    assert_eq!(Grade::from_score(94.9, 100.0), Grade::A);
}

#[test]
fn test_grade_from_score_a_minus() {
    // A- requires 85-89% normalized
    assert_eq!(Grade::from_score(90.1, 106.0), Grade::AMinus); // 85%
    assert_eq!(Grade::from_score(94.3, 106.0), Grade::AMinus); // 89%
    assert_eq!(Grade::from_score(85.0, 100.0), Grade::AMinus);
    assert_eq!(Grade::from_score(89.9, 100.0), Grade::AMinus);
}

#[test]
fn test_grade_from_score_b_plus() {
    // B+ requires 80-84% normalized
    assert_eq!(Grade::from_score(84.8, 106.0), Grade::BPlus); // 80%
    assert_eq!(Grade::from_score(89.0, 106.0), Grade::BPlus); // ~84%
    assert_eq!(Grade::from_score(80.0, 100.0), Grade::BPlus);
    assert_eq!(Grade::from_score(84.9, 100.0), Grade::BPlus);
}

#[test]
fn test_grade_from_score_b() {
    // B requires 70-79% normalized
    assert_eq!(Grade::from_score(74.2, 106.0), Grade::B); // 70%
    assert_eq!(Grade::from_score(83.7, 106.0), Grade::B); // 79%
    assert_eq!(Grade::from_score(70.0, 100.0), Grade::B);
    assert_eq!(Grade::from_score(79.9, 100.0), Grade::B);
}

#[test]
fn test_grade_from_score_c() {
    // C requires 60-69% normalized
    assert_eq!(Grade::from_score(63.6, 106.0), Grade::C); // 60%
    assert_eq!(Grade::from_score(73.1, 106.0), Grade::C); // 69%
    assert_eq!(Grade::from_score(60.0, 100.0), Grade::C);
    assert_eq!(Grade::from_score(69.9, 100.0), Grade::C);
}

#[test]
fn test_grade_from_score_d() {
    // D requires 50-59% normalized
    assert_eq!(Grade::from_score(53.0, 106.0), Grade::D); // 50%
    assert_eq!(Grade::from_score(62.5, 106.0), Grade::D); // 59%
    assert_eq!(Grade::from_score(50.0, 100.0), Grade::D);
    assert_eq!(Grade::from_score(59.9, 100.0), Grade::D);
}

#[test]
fn test_grade_from_score_f() {
    // F is below 50% normalized
    assert_eq!(Grade::from_score(52.0, 106.0), Grade::F); // 49%
    assert_eq!(Grade::from_score(0.0, 106.0), Grade::F); // 0%
    assert_eq!(Grade::from_score(49.9, 100.0), Grade::F);
    assert_eq!(Grade::from_score(0.0, 100.0), Grade::F);
}

#[test]
fn test_grade_from_normalized() {
    // Direct normalized percentage input
    assert_eq!(Grade::from_normalized(100.0), Grade::APlus);
    assert_eq!(Grade::from_normalized(95.0), Grade::APlus);
    assert_eq!(Grade::from_normalized(90.0), Grade::A);
    assert_eq!(Grade::from_normalized(85.0), Grade::AMinus);
    assert_eq!(Grade::from_normalized(80.0), Grade::BPlus);
    assert_eq!(Grade::from_normalized(70.0), Grade::B);
    assert_eq!(Grade::from_normalized(60.0), Grade::C);
    assert_eq!(Grade::from_normalized(50.0), Grade::D);
    assert_eq!(Grade::from_normalized(0.0), Grade::F);
}

#[test]
fn test_grade_display() {
    assert_eq!(format!("{}", Grade::APlus), "A+");
    assert_eq!(format!("{}", Grade::A), "A");
    assert_eq!(format!("{}", Grade::AMinus), "A-");
    assert_eq!(format!("{}", Grade::BPlus), "B+");
    assert_eq!(format!("{}", Grade::B), "B");
    assert_eq!(format!("{}", Grade::C), "C");
    assert_eq!(format!("{}", Grade::D), "D");
    assert_eq!(format!("{}", Grade::F), "F");
}

// ============================================================================
// CategoryScore tests
// ============================================================================

#[test]
fn test_category_score_new() {
    let score = CategoryScore::new(15.0, 25.0);
    assert_eq!(score.earned, 15.0);
    assert_eq!(score.max, 25.0);
}

#[test]
fn test_category_score_percentage() {
    let score = CategoryScore::new(50.0, 100.0);
    assert_eq!(score.percentage(), 50.0);
}

#[test]
fn test_category_score_percentage_zero_max() {
    let score = CategoryScore::new(0.0, 0.0);
    assert_eq!(score.percentage(), 0.0);
}

#[test]
fn test_category_score_is_perfect() {
    let perfect = CategoryScore::new(25.0, 25.0);
    assert!(perfect.is_perfect());

    let not_perfect = CategoryScore::new(24.0, 25.0);
    assert!(!not_perfect.is_perfect());
}

// ============================================================================
// CategoryScores tests
// ============================================================================

// ============================================================================
// RustProjectScore tests
// ============================================================================

// ============================================================================
// ScoreVelocity tests
// ============================================================================

// ============================================================================
// RecommendationPriority tests
// ============================================================================

// ============================================================================
// Recommendation tests
// ============================================================================

// ============================================================================
// ScoreMetadata tests
// ============================================================================

// ============================================================================
// Serialization tests
// ============================================================================

#[test]
fn test_scoring_mode_serialization() {
    let mode = ScoringMode::Full;
    let json = serde_json::to_string(&mode).unwrap();
    let deserialized: ScoringMode = serde_json::from_str(&json).unwrap();
    assert_eq!(mode, deserialized);
}

#[test]
fn test_grade_serialization() {
    let grade = Grade::APlus;
    let json = serde_json::to_string(&grade).unwrap();
    let deserialized: Grade = serde_json::from_str(&json).unwrap();
    assert_eq!(grade, deserialized);
}

#[test]
fn test_category_score_serialization() {
    let score = CategoryScore::new(20.0, 25.0);
    let json = serde_json::to_string(&score).unwrap();
    let deserialized: CategoryScore = serde_json::from_str(&json).unwrap();
    assert_eq!(score.earned, deserialized.earned);
    assert_eq!(score.max, deserialized.max);
}

