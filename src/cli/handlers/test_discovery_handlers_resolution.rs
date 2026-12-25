/// Phase 6: Resolve paths - Find test file paths from test names
async fn handle_resolve_paths(input: &Path, output: &Path, project_path: &Path) -> Result<()> {
    crate::status_println!("🔍 Resolving test file paths");
    crate::status_println!("   Project: {}", project_path.display());
    crate::status_println!();

    // Read discovery report
    let content = std::fs::read_to_string(input).context("Failed to read discovery report")?;
    let mut report: DiscoveryReport =
        serde_json::from_str(&content).context("Failed to parse discovery report")?;

    println!(
        "   Found {} failures to resolve",
        report.test_failures.len()
    );

    // Build test name -> file mapping
    let test_file_map = build_test_file_map(project_path)?;
    println!("   Found {} test files", test_file_map.len());

    // Resolve paths
    let mut resolved = 0;
    for failure in &mut report.test_failures {
        match resolve_test_path(&failure.name, &test_file_map)[..] {
            [path] => {
                failure.file = path.clone();
                resolved += 1;
            }
            [] => {}
            ref several => {
                let files: Vec<_> = several
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect();
                println!(
                    "   {} is in several files: {}",
                    failure.name,
                    files.join(", ")
                );
            }
        }
    }

    println!(
        "   Resolved {} of {} paths",
        resolved,
        report.test_failures.len()
    );

    // Write output
    let json = serde_json::to_string_pretty(&report)?;
    std::fs::write(output, json)?;

    crate::status_println!("\n✅ Output written to: {}", output.display());

    Ok(())
}

/// The tests of a project by name: the file, and the name behind its modules.
type TestFileMap = std::collections::BTreeMap<String, Vec<(PathBuf, String)>>;

/// Build mapping of test function names to file paths
fn build_test_file_map(project_path: &Path) -> Result<TestFileMap> {
    let mut map = TestFileMap::new();
    // Build output and hidden folders can hold a copy of every test.
    let is_source = |entry: &walkdir::DirEntry| {
        let name = entry.file_name().to_string_lossy();
        entry.depth() == 0 || !(name == "target" || name.starts_with('.'))
    };
    let entries = walkdir::WalkDir::new(project_path)
        .sort_by_file_name()
        .into_iter();
    for entry in entries.filter_entry(is_source).flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let content = std::fs::read_to_string(path).unwrap_or_default();
            for test in test_functions(&content) {
                let places = map.entry(test.name().to_string()).or_default();
                places.push((path.to_path_buf(), test.path));
            }
        }
    }
    Ok(map)
}

/// The files a test can be in: one, unless several have a test of that name and its modules do
/// not tell them apart.
fn resolve_test_path<'a>(test_name: &str, map: &'a TestFileMap) -> Vec<&'a PathBuf> {
    let name = test_name.rsplit("::").next().unwrap_or(test_name);
    let places = map.get(name).map_or(&[][..], Vec::as_slice);
    let files = |only_fitting: bool| {
        let fits = |place: &&(PathBuf, String)| !only_fitting || is_place_of(test_name, place);
        let mut files: Vec<_> = places.iter().filter(fits).map(|(file, _)| file).collect();
        files.dedup();
        files
    };
    let fitting = files(true);
    if fitting.len() == 1 {
        return fitting;
    }
    files(false)
}

/// Whether `a::tests::works` can be the test `tests::works` of the file `src/a.rs`.
fn is_place_of(test_name: &str, (file, path): &(PathBuf, String)) -> bool {
    let file = file.with_extension("");
    let mut place: Vec<_> = file.iter().map(|part| part.to_string_lossy()).collect();
    if place
        .last()
        .is_some_and(|last| ["mod", "lib", "main"].contains(&last.as_ref()))
    {
        place.pop();
    }
    let has = place.iter().map(AsRef::as_ref).chain(path.split("::"));
    let has: Vec<&str> = has.collect();
    let wanted: Vec<&str> = test_name.split("::").collect();
    has.ends_with(&wanted)
}

/// Passed, failed and ignored tests: the sum of all `test result:` lines, because `cargo test`
/// prints one for each test program.
fn parse_test_summary(stdout: &str, stderr: &str) -> (usize, usize, usize) {
    let summaries = stdout.lines().chain(stderr.lines());
    summaries
        .filter(|line| line.trim_start().starts_with("test result:"))
        .fold((0, 0, 0), |(passed, failed, ignored), line| {
            let count = |word| extract_number(line, word).unwrap_or(0);
            (
                passed + count("passed"),
                failed + count("failed"),
                ignored + count("ignored"),
            )
        })
}

/// Extract number before keyword
fn extract_number(line: &str, keyword: &str) -> Option<usize> {
    if let Some(pos) = line.find(keyword) {
        // Look backwards for the number
        let before = line.get(..pos).unwrap_or_default();
        let parts: Vec<&str> = before.split_whitespace().collect();
        if let Some(num_str) = parts.last() {
            return num_str.parse().ok();
        }
    }
    None
}
