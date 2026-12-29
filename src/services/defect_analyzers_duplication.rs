// DuplicationDefectAnalyzer: every copy of a function is one defect.

#[async_trait]
impl DefectAnalyzer for DuplicationDefectAnalyzer {
    type Config = DuplicationConfig;

    async fn analyze(&self, project_path: &Path, config: Self::Config) -> Result<Vec<Defect>> {
        let options = Options {
            threshold: config.min_similarity,
            ..Options::default()
        };
        let report = project::measure(project_path, &Paths::default(), Some(&options));
        let blocks = report.duplicate_blocks.iter().chain(&report.similar_blocks);
        let places = blocks.flat_map(|block| block.locations.iter().map(move |at| (block, at)));
        Ok(places
            .enumerate()
            .map(|(i, (block, place))| clone_to_defect(block, place, i + 1))
            .collect())
    }
}

fn clone_to_defect(block: &DuplicateBlock, place: &DuplicateLocation, index: usize) -> Defect {
    let copies = block.locations.len();
    let total_lines = block.lines * copies;
    let severity = match block.clone_type {
        CloneType::Exact if total_lines > 50 => Severity::High,
        CloneType::Exact => Severity::Medium,
        CloneType::Renamed if total_lines > 30 => Severity::Medium,
        CloneType::Renamed | CloneType::NearMiss => Severity::Low,
    };
    let kind = block.clone_type.label();
    Defect {
        id: format!("DUP-{index:04}"),
        severity,
        category: DefectCategory::Duplication,
        file_path: PathBuf::from(&place.file),
        line_start: place.start_line as u32,
        line_end: Some(place.end_line as u32),
        column_start: None,
        column_end: None,
        message: format!(
            "`{}` is one of {copies} functions with the same content ({kind}, {} lines, \
             {:.0}% similarity, group {})",
            place.name,
            place.end_line + 1 - place.start_line,
            block.similarity * 100.0,
            block.hash
        ),
        rule_id: format!("duplication-{kind}"),
        fix_suggestion: Some("Keep one of the functions and call it from the other places".into()),
        metrics: HashMap::from([
            ("similarity".to_string(), block.similarity),
            ("total_lines".to_string(), total_lines as f64),
            ("group_size".to_string(), copies as f64),
        ]),
    }
}
