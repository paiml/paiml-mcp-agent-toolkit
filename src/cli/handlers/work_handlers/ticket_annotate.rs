/// Handle `pmat work annotate` — show unified quality metrics for a ticket.
/// Redesigned under Functional Core / Imperative Shell for 100% coverage (GH-2666).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_work_annotate(
    id: String,
    path: Option<PathBuf>,
    format: crate::cli::commands::AnnotateOutputFormat,
    with_churn: bool,
    churn_days: u32,
) -> Result<()> {
    use crate::cli::commands::AnnotateOutputFormat;

    let project_path = path.unwrap_or_else(|| PathBuf::from("."));
    let roadmap_path = project_path.join("docs/roadmaps/roadmap.yaml");
    let service = RoadmapService::new(&roadmap_path);

    if !service.exists() {
        anyhow::bail!(
            "No roadmap found at {}. Run 'pmat work init' first.",
            roadmap_path.display()
        );
    }

    let item = find_item_fuzzy(&service, &id)?;
    let annotations = collect_ticket_annotations(&item, &project_path, with_churn, churn_days).await;

    match format {
        AnnotateOutputFormat::Text => print_annotations_text(&annotations),
        AnnotateOutputFormat::Json => print_annotations_json(&annotations)?,
        AnnotateOutputFormat::Markdown => print_annotations_markdown(&annotations),
    }

    Ok(())
}

async fn collect_ticket_annotations(
    item: &crate::models::roadmap::RoadmapItem,
    project_path: &Path,
    with_churn: bool,
    churn_days: u32,
) -> TicketAnnotations {
    use crate::services::spec_parser::SpecParser;

    let spec_score = item.spec.as_ref().and_then(|spec_path| {
        let full = project_path.join(spec_path);
        let spec = SpecParser::new().parse_file(&full).ok()?;
        Some(calculate_spec_score_simple(&spec))
    });

    let related_files = find_related_files(item, project_path);
    let (avg_tdg, file_tdg_scores) = compute_related_tdg(project_path, &related_files).await;
    let coverage_percent = detect_coverage_percent(project_path);

    let (total_churn, churn_hotspots, repeated_fixes) = if with_churn && !related_files.is_empty() {
        let churn = analyze_churn_simple(project_path, &related_files, churn_days);
        (
            Some(churn.total_commits),
            churn.hotspots,
            churn.repeated_fixes,
        )
    } else {
        (None, Vec::new(), Vec::new())
    };

    TicketAnnotations {
        ticket_id: item.id.clone(),
        title: item.title.clone(),
        status: format!("{:?}", item.status),
        priority: format!("{:?}", item.priority),
        spec_path: item.spec.clone(),
        spec_score,
        files: related_files,
        avg_tdg,
        file_tdg_scores,
        total_churn,
        churn_hotspots,
        coverage_percent,
        repeated_fixes,
    }
}

async fn compute_related_tdg(
    project_path: &Path,
    related_files: &[PathBuf],
) -> (Option<f64>, Vec<FileTdgScore>) {
    if related_files.is_empty() {
        return (None, Vec::new());
    }
    let calculator = crate::services::tdg_calculator::TDGCalculator::new()
        .with_project_root(project_path.to_path_buf());

    let mut scores = Vec::new();
    let mut sum = 0.0;
    for file in related_files {
        if let Ok(score) = calculator.calculate_file(&project_path.join(file)).await {
            sum += score.value;
            scores.push(FileTdgScore {
                file: file.to_string_lossy().to_string(),
                score: score.value,
                severity: format!("{:?}", score.severity),
            });
        }
    }
    let avg = (!scores.is_empty()).then(|| sum / scores.len() as f64);
    (avg, scores)
}

#[derive(Debug, Clone, serde::Serialize)]
struct TicketAnnotations {
    ticket_id: String,
    title: String,
    status: String,
    priority: String,
    spec_path: Option<PathBuf>,
    spec_score: Option<f64>,
    files: Vec<PathBuf>,
    avg_tdg: Option<f64>,
    file_tdg_scores: Vec<FileTdgScore>,
    total_churn: Option<usize>,
    churn_hotspots: Vec<String>,
    coverage_percent: Option<f64>,
    repeated_fixes: Vec<RepeatedFix>,
}

#[derive(Debug, Clone, serde::Serialize)]
struct FileTdgScore {
    file: String,
    score: f64,
    severity: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
struct RepeatedFix {
    file: String,
    line_range: String,
    fix_count: usize,
    description: String,
}

struct ChurnResult {
    total_commits: usize,
    hotspots: Vec<String>,
    repeated_fixes: Vec<RepeatedFix>,
}

#[provable_contracts_macros::contract(
    "work-handlers-v1.yaml",
    equation = "spec_score_bounded_monotonic"
)]
fn calculate_spec_score_simple(spec: &crate::services::spec_parser::ParsedSpec) -> f64 {
    let mut score = 0.0;
    if !spec.issue_refs.is_empty() {
        score += 10.0;
    }
    score += (spec.code_examples.len().min(5) * 4) as f64;
    score += (spec.acceptance_criteria.len().min(10)) as f64 * 2.5;
    score += (spec.claims.len().min(15)) as f64;
    if !spec.title.is_empty() {
        score += 5.0;
    }
    score += (spec.test_requirements.len().min(5) * 3) as f64;
    let citations = count_unique_citations(&spec.raw_content);
    score += (citations.min(5) * 2) as f64;
    score.min(100.0)
}

fn count_unique_citations(raw_content: &str) -> usize {
    let mut seen = std::collections::HashSet::new();
    let bytes = raw_content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > start && j < bytes.len() && bytes[j] == b']' {
                seen.insert(&raw_content[start..j]);
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    seen.len()
}

/// Extract file paths mentioned in backticks inside a spec file.
fn extract_files_from_spec(spec_path: &Path, project_path: &Path) -> Vec<PathBuf> {
    let Ok(content) = std::fs::read_to_string(project_path.join(spec_path)) else {
        return Vec::new();
    };
    extract_source_paths_from_markdown(&content)
        .into_iter()
        .filter(|p| project_path.join(p).exists())
        .collect()
}

fn extract_source_paths_from_markdown(content: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut parts = content.split('`');
    let _ = parts.next();
    while let Some(token) = parts.next() {
        let is_src = token.ends_with(".rs")
            || token.ends_with(".ts")
            || token.ends_with(".py")
            || token.ends_with(".go")
            || token.ends_with(".js");
        if is_src
            && !token.is_empty()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
        {
            out.push(PathBuf::from(token));
        }
        let _ = parts.next();
    }
    out
}

/// Extract file paths from item labels.
fn extract_files_from_labels(labels: &[String], project_path: &Path) -> Vec<PathBuf> {
    labels
        .iter()
        .filter(|label| label.ends_with(".rs") || label.ends_with(".ts"))
        .filter(|label| project_path.join(label).exists())
        .map(PathBuf::from)
        .collect()
}

fn find_related_files(
    item: &crate::models::roadmap::RoadmapItem,
    project_path: &Path,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(ref spec_path) = item.spec {
        files.extend(extract_files_from_spec(spec_path, project_path));
    }
    files.extend(extract_files_from_labels(&item.labels, project_path));
    files.sort();
    files.dedup();
    files.into_iter().take(10).collect()
}

fn classify_file_churn(
    file: &Path,
    commit_count: usize,
    fix_count: usize,
    days: u32,
) -> (Option<String>, Option<RepeatedFix>) {
    let hotspot = (commit_count > 5).then(|| format!("{}: {} commits", file.display(), commit_count));
    let repeated = (fix_count >= 2).then(|| RepeatedFix {
        file: file.to_string_lossy().to_string(),
        line_range: "various".to_string(),
        fix_count,
        description: format!("{fix_count} fix commits in {days} days (Tarantula alert)"),
    });
    (hotspot, repeated)
}

fn count_git_log_lines(project_path: &Path, args: &[&str]) -> usize {
    std::process::Command::new("git")
        .args(args)
        .current_dir(project_path)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count())
        .unwrap_or(0)
}

fn analyze_churn_simple(project_path: &Path, files: &[PathBuf], days: u32) -> ChurnResult {
    let since = format!("--since={days} days ago");
    let mut total_commits = 0;
    let mut hotspots = Vec::new();
    let mut repeated_fixes = Vec::new();

    for file in files {
        let file_str = file.to_string_lossy();
        let commits = count_git_log_lines(project_path, &["log", "--oneline", &since, "--", &file_str]);
        let fixes = count_git_log_lines(
            project_path,
            &["log", "--oneline", &since, "--grep=fix", "-i", "--", &file_str],
        );
        total_commits += commits;
        let (hs, rf) = classify_file_churn(file, commits, fixes, days);
        if let Some(h) = hs {
            hotspots.push(h);
        }
        if let Some(r) = rf {
            repeated_fixes.push(r);
        }
    }

    ChurnResult {
        total_commits,
        hotspots,
        repeated_fixes,
    }
}

/// Convert TDG score (0-5) to human-readable severity label.
fn tdg_severity_label(score: f64) -> &'static str {
    if score <= 1.0 {
        "Excellent"
    } else if score <= 2.0 {
        "Good"
    } else if score <= 3.0 {
        "Moderate"
    } else {
        "Critical"
    }
}

/// Pure LCOV coverage percentage parser (`work-handlers-v1.yaml`).
#[provable_contracts_macros::contract(
    "work-handlers-v1.yaml",
    equation = "lcov_coverage_ratio_bounded"
)]
fn parse_lcov_coverage_percent(content: &str) -> Option<f64> {
    let mut lines_found: usize = 0;
    let mut lines_hit: usize = 0;
    for line in content.lines() {
        if let Some(num) = line.strip_prefix("LF:") {
            lines_found += num.parse::<usize>().unwrap_or(0);
        } else if let Some(num) = line.strip_prefix("LH:") {
            lines_hit += num.parse::<usize>().unwrap_or(0);
        }
    }
    (lines_found > 0).then(|| ((lines_hit.min(lines_found) as f64) / (lines_found as f64)) * 100.0)
}

/// Detect project coverage from LCOV report at standard locations.
fn detect_coverage_percent(project_path: &Path) -> Option<f64> {
    let candidates = [
        project_path.join("target/coverage/lcov.info"),
        project_path.join("target/llvm-cov/lcov.info"),
        project_path.join("coverage/lcov.info"),
        project_path.join("lcov.info"),
    ];
    let lcov_path = candidates.iter().find(|p| p.exists())?;
    let content = std::fs::read_to_string(lcov_path).ok()?;
    parse_lcov_coverage_percent(&content)
}

#[cfg(test)]
mod ticket_annotate_tests {
    use super::*;
    use crate::cli::commands::AnnotateOutputFormat;
    use crate::models::roadmap::{Priority, Roadmap, RoadmapItem};
    use crate::services::spec_parser::{
        AcceptanceCriterion, CodeExample, ParsedSpec, TestRequirement, ValidationClaim,
    };

    #[test]
    fn test_pure_spec_score_citations_lcov_and_severity() {
        assert_eq!(tdg_severity_label(0.5), "Excellent");
        assert_eq!(tdg_severity_label(1.5), "Good");
        assert_eq!(tdg_severity_label(2.5), "Moderate");
        assert_eq!(tdg_severity_label(4.0), "Critical");

        assert_eq!(parse_lcov_coverage_percent(""), None);
        assert_eq!(parse_lcov_coverage_percent("LF:0\nLH:0\n"), None);
        let pct = parse_lcov_coverage_percent("LF:100\nLH:95\n").expect("ok");
        assert!((pct - 95.0).abs() < 1e-6);

        assert_eq!(count_unique_citations("see [1] and [2] and [1] and [x]"), 2);

        let spec = ParsedSpec {
            path: PathBuf::from("s.md"),
            title: "Demo".into(),
            issue_refs: vec!["#1".into()],
            status: None,
            claims: vec![
                ValidationClaim {
                    id: "c".into(),
                    text: "t".into(),
                    line: 1,
                    category: crate::services::spec_parser::ClaimCategory::Implementation,
                    automatable: true,
                    validation_cmd: None,
                    expected_pattern: None,
                };
                16
            ],
            code_examples: vec![
                CodeExample {
                    language: "rust".into(),
                    code: "fn a() {}".into(),
                    line: 1,
                    executable: false,
                };
                6
            ],
            acceptance_criteria: vec![
                AcceptanceCriterion {
                    text: "ac".into(),
                    complete: false,
                    line: 1,
                };
                12
            ],
            test_requirements: vec![
                TestRequirement {
                    text: "tr".into(),
                    test_type: "unit".into(),
                    code_path: None,
                };
                6
            ],
            raw_content: "[1] [2] [3] [4] [5] [6]".into(),
        };
        assert_eq!(calculate_spec_score_simple(&spec), 100.0);

        let empty_spec = ParsedSpec {
            path: PathBuf::from("e.md"),
            title: String::new(),
            issue_refs: vec![],
            status: None,
            claims: vec![],
            code_examples: vec![],
            acceptance_criteria: vec![],
            test_requirements: vec![],
            raw_content: String::new(),
        };
        assert_eq!(calculate_spec_score_simple(&empty_spec), 0.0);

        let paths = extract_source_paths_from_markdown("See `src/a.rs` and `foo.md` and `b.ts`.");
        assert_eq!(paths, vec![PathBuf::from("src/a.rs"), PathBuf::from("b.ts")]);

        let (hs, rf) = classify_file_churn(Path::new("src/a.rs"), 7, 3, 30);
        assert!(hs.expect("ok").contains("7 commits"));
        assert_eq!(rf.expect("ok").fix_count, 3);
        assert_eq!(classify_file_churn(Path::new("src/a.rs"), 2, 1, 30), (None, None));
    }

    #[test]
    fn test_format_annotations_all_variants() {
        let minimal = TicketAnnotations {
            ticket_id: "T-1".into(),
            title: "Minimal".into(),
            status: "Planned".into(),
            priority: "Medium".into(),
            spec_path: None,
            spec_score: None,
            files: vec![],
            avg_tdg: None,
            file_tdg_scores: vec![],
            total_churn: None,
            churn_hotspots: vec![],
            coverage_percent: None,
            repeated_fixes: vec![],
        };
        print_annotations_text(&minimal);
        print_annotations_json(&minimal).expect("ok");
        print_annotations_markdown(&minimal);

        let rich = TicketAnnotations {
            ticket_id: "T-2".into(),
            title: "Rich".into(),
            status: "InProgress".into(),
            priority: "High".into(),
            spec_path: Some(PathBuf::from("docs/spec.md")),
            spec_score: Some(98.0),
            files: vec![PathBuf::from("src/a.rs")],
            avg_tdg: Some(1.2),
            file_tdg_scores: vec![
                FileTdgScore { file: "src/a.rs".into(), score: 1.2, severity: "Good".into() },
                FileTdgScore { file: "src/b.rs".into(), score: 2.8, severity: "Moderate".into() },
                FileTdgScore { file: "src/c.rs".into(), score: 4.5, severity: "Critical".into() },
            ],
            total_churn: Some(12),
            churn_hotspots: vec!["src/a.rs: 12 commits".into()],
            coverage_percent: Some(96.5),
            repeated_fixes: vec![RepeatedFix {
                file: "src/a.rs".into(),
                line_range: "various".into(),
                fix_count: 3,
                description: "3 fix commits".into(),
            }],
        };
        print_annotations_text(&rich);
        print_annotations_json(&rich).expect("ok");
        print_annotations_markdown(&rich);

        let low = TicketAnnotations {
            spec_score: Some(60.0),
            avg_tdg: Some(3.0),
            coverage_percent: Some(80.0),
            ..rich.clone()
        };
        print_annotations_text(&low);
        print_annotations_markdown(&low);

        let crit = TicketAnnotations {
            avg_tdg: Some(4.2),
            ..low
        };
        print_annotations_text(&crit);

        let no_score_spec = TicketAnnotations {
            spec_path: Some(PathBuf::from("docs/unscored.md")),
            spec_score: None,
            ..minimal
        };
        print_annotations_text(&no_score_spec);
        print_annotations_markdown(&no_score_spec);
    }

    #[tokio::test]
    async fn test_handle_work_annotate_end_to_end() {
        let dir = tempfile::tempdir().expect("ok");
        let err = handle_work_annotate(
            "T-1".into(),
            Some(dir.path().to_path_buf()),
            AnnotateOutputFormat::Text,
            false,
            30,
        )
        .await;
        assert!(err.is_err());

        std::fs::create_dir_all(dir.path().join("docs/roadmaps")).expect("ok");
        std::fs::create_dir_all(dir.path().join("src")).expect("ok");
        std::fs::write(dir.path().join("src/lib.rs"), "pub fn ok() -> i32 { 1 }\n").expect("ok");
        std::fs::write(
            dir.path().join("docs/spec.md"),
            "# Spec\nTouches `src/lib.rs` and `src/missing.rs` [1]\n",
        )
        .expect("ok");
        std::fs::write(dir.path().join("lcov.info"), "LF:10\nLH:10\n").expect("ok");

        let mut item = RoadmapItem::new("T-10".into(), "Demo".into());
        item.priority = Priority::High;
        item.spec = Some(PathBuf::from("docs/spec.md"));
        item.labels = vec!["src/lib.rs".into(), "not-a-file.rs".into()];
        let mut roadmap = Roadmap::default();
        roadmap.roadmap.push(item);
        let svc = RoadmapService::new(dir.path().join("docs/roadmaps/roadmap.yaml"));
        svc.save(&roadmap).expect("ok");

        // Missing path / default-cwd / empty-related / unparseable-related branches
        let _ = handle_work_annotate(
            "__NO_SUCH_TICKET_ID__".into(),
            None,
            AnnotateOutputFormat::Text,
            false,
            30,
        )
        .await;
        assert_eq!(compute_related_tdg(dir.path(), &[]).await.0, None);
        assert_eq!(
            compute_related_tdg(dir.path(), &[PathBuf::from("src/does_not_exist.rs")])
                .await
                .0,
            None
        );
        let no_spec_item = RoadmapItem::new("T-NOSPEC".into(), "No spec".into());
        assert!(find_related_files(&no_spec_item, dir.path()).is_empty());

        // Missing spec file branch
        assert!(extract_files_from_spec(Path::new("docs/no_such_spec.md"), dir.path()).is_empty());

        handle_work_annotate(
            "T-10".into(),
            Some(dir.path().to_path_buf()),
            AnnotateOutputFormat::Text,
            true,
            30,
        )
        .await
        .expect("ok");
        handle_work_annotate(
            "T-10".into(),
            Some(dir.path().to_path_buf()),
            AnnotateOutputFormat::Json,
            false,
            30,
        )
        .await
        .expect("ok");
        handle_work_annotate(
            "T-10".into(),
            Some(dir.path().to_path_buf()),
            AnnotateOutputFormat::Markdown,
            false,
            30,
        )
        .await
        .expect("ok");

        // Also test git churn hotspot + repeated fix path in a real temp git repo.
        let _ = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status();
        let _ = std::process::Command::new("git")
            .args(["config", "user.email", "test@example.com"])
            .current_dir(dir.path())
            .status();
        let _ = std::process::Command::new("git")
            .args(["config", "user.name", "Test"])
            .current_dir(dir.path())
            .status();
        for i in 0..6 {
            std::fs::write(
                dir.path().join("src/lib.rs"),
                format!("pub fn ok() -> i32 {{ {i} }}\n"),
            )
            .expect("ok");
            let _ = std::process::Command::new("git")
                .args(["add", "src/lib.rs"])
                .current_dir(dir.path())
                .status();
            let _ = std::process::Command::new("git")
                .args(["commit", "--no-verify", "-q", "-m", &format!("fix: iter {i}")])
                .current_dir(dir.path())
                .status();
        }
        let churn = analyze_churn_simple(dir.path(), &[PathBuf::from("src/lib.rs")], 30);
        assert!(churn.total_commits >= 6);
        assert!(!churn.hotspots.is_empty());
        assert!(!churn.repeated_fixes.is_empty());
    }
}

#[cfg(test)]
mod tdg_severity_label_tests {
    use super::tdg_severity_label;

    #[test]
    fn tdg_severity_label_puts_each_upper_edge_in_the_better_band() -> anyhow::Result<()> {
        assert_eq!(tdg_severity_label(1.0), "Excellent");
        assert_eq!(tdg_severity_label(2.0), "Good");
        assert_eq!(tdg_severity_label(3.0), "Moderate");
        Ok(())
    }

    #[test]
    fn tdg_severity_label_names_each_band_for_interior_scores() -> anyhow::Result<()> {
        assert_eq!(tdg_severity_label(0.25), "Excellent");
        assert_eq!(tdg_severity_label(1.75), "Good");
        assert_eq!(tdg_severity_label(2.25), "Moderate");
        assert_eq!(tdg_severity_label(3.5), "Critical");
        assert_eq!(tdg_severity_label(5.0), "Critical");
        Ok(())
    }
}
