/// Test file edit for marking
#[derive(Debug, Clone)]
struct TestEdit {
    /// File path
    file: PathBuf,
    /// Test function name
    test_name: String,
    /// Line number (if known)
    line: Option<u32>,
    /// Ignore reason
    reason: String,
}

/// Phase 3: Mark - Add #[ignore] attributes
async fn handle_mark(input: &Path, apply: bool) -> Result<()> {
    use crate::cli::colors as c;
    println!("{}", c::label("Marking tests as #[ignore]"));
    if !apply {
        println!("   {}", c::dim("(DRY RUN - use --apply to make changes)"));
    }
    println!();

    // Read categorization report
    let content = std::fs::read_to_string(input).context("Failed to read categorization report")?;
    let report: CategorizationReport =
        serde_json::from_str(&content).context("Failed to parse categorization report")?;

    // Collect all edits needed
    let mut edits: Vec<TestEdit> = Vec::new();
    for group in &report.groups {
        for test in &group.tests {
            edits.push(TestEdit {
                file: test.file.clone(),
                test_name: test.name.clone(),
                line: test.line,
                reason: group.ignore_reason.clone(),
            });
        }
    }

    println!(
        "   Found {} tests to mark across files",
        c::number(&edits.len().to_string())
    );

    // Group edits by file
    let mut by_file: std::collections::HashMap<PathBuf, Vec<TestEdit>> =
        std::collections::HashMap::new();
    for edit in edits {
        by_file.entry(edit.file.clone()).or_default().push(edit);
    }

    println!(
        "   {}: {}",
        c::dim("Files to modify"),
        c::number(&by_file.len().to_string())
    );
    println!();

    let mut modified_count = 0;
    let mut error_count = 0;
    let mut not_found = 0;

    for (file, file_edits) in &by_file {
        if !file.exists() || file.to_string_lossy() == "unknown" {
            // Try to resolve file from test name
            println!(
                "   {} Skipping {} (file not found)",
                c::warn(""),
                c::path(&file.display().to_string())
            );
            not_found += file_edits.len();
            continue;
        }

        match mark_tests_in_file(file, file_edits, apply) {
            Ok((count, missing)) => {
                modified_count += count;
                not_found += missing;
                if apply {
                    println!(
                        "   {} Modified {} tests in {}",
                        c::pass(""),
                        c::number(&count.to_string()),
                        c::path(&file.display().to_string())
                    );
                } else {
                    println!(
                        "   {} Would modify {} tests in {}",
                        c::dim(""),
                        c::number(&count.to_string()),
                        c::path(&file.display().to_string())
                    );
                }
            }
            Err(e) => {
                error_count += 1;
                println!(
                    "   {} Error in {}: {}",
                    c::fail(""),
                    c::path(&file.display().to_string()),
                    e
                );
            }
        }
    }

    println!();
    let summary = marking_summary(apply, modified_count, error_count, not_found);
    println!("{summary}");
    if !apply {
        println!("   {}", c::dim("Run with --apply to make changes"));
    }

    if error_count > 0 {
        anyhow::bail!("tests in {error_count} file(s) could not be marked");
    }
    if not_found > 0 {
        anyhow::bail!(
            "{not_found} test(s) were not found, so they are not marked: \
             `pmat test-discovery resolve-paths` looks for their files"
        );
    }
    Ok(())
}

/// A green check mark only when every test of the report is marked.
fn marking_summary(apply: bool, modified: usize, errors: usize, not_found: usize) -> String {
    use crate::cli::colors as c;
    let what = if apply { "modified" } else { "would be modified (dry run)" };
    let text = format!("{modified} tests {what}, {errors} errors, {not_found} not found");
    if errors + not_found > 0 {
        return c::warn(&text);
    }
    c::pass(&text)
}

/// Mark tests in a single file. Every other line stays as it is. Returns how many tests are
/// marked now, and how many the file does not have.
fn mark_tests_in_file(file: &Path, edits: &[TestEdit], apply: bool) -> Result<(usize, usize)> {
    let content = std::fs::read_to_string(file)?;
    let mut lines: Vec<String> = content.split_inclusive('\n').map(str::to_string).collect();
    let (mut modified, mut missing) = (0, 0);

    for edit in edits {
        let name = edit.test_name.split("::").last().unwrap_or(&edit.test_name);
        let Some(at) = find_test(&lines, name)? else {
            missing += 1;
            continue;
        };
        if attributes(&lines, at).any(|attribute| attribute.starts_with("ignore")) {
            continue; // Already marked
        }
        let line = &lines[at];
        let indent = &line[..line.len() - line.trim_start().len()];
        let end = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
        lines.insert(at, format!("{indent}#[ignore = \"{}\"]{end}", edit.reason));
        modified += 1;
    }

    if apply && modified > 0 {
        std::fs::write(file, lines.concat())?;
    }

    Ok((modified, missing))
}

/// The attributes of the function in a line, without their `#[`. Comments, blank lines and the
/// other lines of a long attribute can be between them and the function.
fn attributes(lines: &[String], at: usize) -> impl Iterator<Item = &str> {
    let is_other_code = |line: &&String| {
        let code = line.split("//").next().unwrap_or_default().trim_end();
        code.ends_with(['{', '}', ';'])
    };
    let above = lines[..at].iter().rev().take_while(move |line| !is_other_code(line));
    std::iter::once(&lines[at])
        .chain(above)
        .filter(|line| line.trim_start().starts_with("#["))
        .flat_map(|line| line.split("#[").skip(1))
}

/// `#[test]`, `#[tokio::test(…)]`, `#[rstest]`, but not `#[cfg(test)]`.
fn is_test_attribute(attribute: &str) -> bool {
    let is_path = |c: char| c.is_alphanumeric() || c == '_' || c == ':';
    let path = attribute.split(|c| !is_path(c)).next();
    path.unwrap_or_default().contains("test")
}

/// The line of `fn name(` when that is a test. Other functions of that name do not count.
fn find_test(lines: &[String], name: &str) -> Result<Option<usize>> {
    let pattern = format!("fn {name}(");
    let is_test = |at: &usize| attributes(lines, *at).any(is_test_attribute);
    let functions = (0..lines.len()).filter(|at| lines[*at].contains(&pattern));
    let tests: Vec<_> = functions.filter(is_test).collect();
    match tests[..] {
        [at] => Ok(Some(at)),
        [] => Ok(None),
        _ => anyhow::bail!("several tests are called {name}: mark the test by hand"),
    }
}

/// Phase 4: Verify - Ensure all tests pass
async fn handle_verify(path: &Path) -> Result<()> {
    use crate::cli::colors as c;
    println!(
        "{} Verifying tests pass in {}",
        c::pass(""),
        c::path(&path.display().to_string())
    );
    println!();

    // Run cargo test
    let mut cmd = Command::new("cargo");
    cmd.arg("test")
        .arg("--workspace")
        .arg("--")
        .arg("--include-ignored")
        .current_dir(path);

    println!(
        "{} Running: {}",
        c::label(""),
        c::dim("cargo test --workspace -- --include-ignored")
    );
    println!(
        "   {}",
        c::dim("(This includes ignored tests to verify they're marked correctly)")
    );
    println!();

    let output = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .context("Failed to run cargo test")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    // Parse results
    let (passed, failed, ignored) = parse_test_summary(&stdout, &stderr);

    println!("{}", c::subheader("Test Results:"));
    println!(
        "   {} Passed: {}",
        c::pass(""),
        c::number(&passed.to_string())
    );
    println!(
        "   {} Failed: {}",
        c::fail(""),
        if failed > 0 {
            format!("{}{}{}", c::BOLD_RED, failed, c::RESET)
        } else {
            failed.to_string()
        }
    );
    println!(
        "   {} Ignored: {}",
        c::skip(""),
        c::number(&ignored.to_string())
    );
    println!();

    if failed > 0 {
        println!(
            "{} {} tests still failing!",
            c::warn(""),
            failed
        );
        println!(
            "   {}",
            c::dim("Run 'pmat test-discovery run' to discover remaining failures")
        );
        anyhow::bail!("{} tests still failing", failed);
    }
    check_all_tests_ran(&output.status, &stdout, &stderr)?;
    println!("{}", c::pass("All tests passing or properly ignored!"));

    Ok(())
}

/// No failed test is no success when `cargo test` did not finish, or ran nothing: code that
/// does not compile was "All tests passing or properly ignored!".
fn check_all_tests_ran(
    status: &std::process::ExitStatus,
    stdout: &str,
    stderr: &str,
) -> Result<()> {
    check_runner_actually_ran(status, stdout, stderr)?;
    if !status.success() {
        anyhow::bail!("`cargo test` failed ({status}):\n{}", stderr.trim());
    }
    if parse_test_summary(stdout, stderr) == (0, 0, 0) {
        anyhow::bail!("`cargo test` found no tests");
    }
    Ok(())
}

#[cfg(test)]
mod marking_tests {
    use super::*;

    fn mark(text: &str, names: &[&str]) -> Result<((usize, usize), String)> {
        let file = tempfile::NamedTempFile::new()?;
        std::fs::write(file.path(), text)?;
        let edit = |name: &&str| TestEdit {
            file: file.path().to_path_buf(),
            test_name: name.to_string(),
            line: None,
            reason: "slow".to_string(),
        };
        let edits: Vec<_> = names.iter().map(edit).collect();
        let marked = mark_tests_in_file(file.path(), &edits, true)?;
        Ok((marked, std::fs::read_to_string(file.path())?))
    }

    const FILE: &str = "\
fn load() {}

mod tests {
    #[test]
    fn load() {}

    #[test]
    #[ignore = \"why\"]
    #[should_panic]
    fn marked() {}

    #[tokio::test]
    async fn save() {}
}
";

    /// GH-2710: the last newline was lost, and the attribute went to the first function of
    /// that name.
    #[test]
    fn a_mark_changes_nothing_else() {
        for end in ["\n", "\r\n"] {
            let text = FILE.replace('\n', end);
            let ignored = |attribute: &str, function: &str| {
                let line = |text: &str| format!("    {text}{end}");
                let (old, new) = (line(attribute), line("#[ignore = \"slow\"]"));
                (old.clone() + &line(function), old + &new + &line(function))
            };
            let (load, new_load) = ignored("#[test]", "fn load() {}");
            let (save, new_save) = ignored("#[tokio::test]", "async fn save() {}");
            let names = ["tests::load", "tests::save", "tests::marked", "tests::gone"];
            let (marked, now) = mark(&text, &names).expect("mark");
            assert_eq!(marked, (2, 1), "`gone` is not there");
            assert_eq!(now, text.replace(&load, &new_load).replace(&save, &new_save));
        }
    }

    #[test]
    fn two_tests_of_one_name_are_left_to_the_user() {
        let twice = "#[test]\nfn a() {}\nmod m {\n#[test]\nfn a() {}\n}\n";
        assert!(mark(twice, &["m::a"]).is_err());
    }

    /// A helper with the name of the test was marked when the file did not have the test.
    #[test]
    fn only_tests_are_marked() {
        let helper = "fn load() {}\n";
        let (marked, now) = mark(helper, &["tests::load"]).expect("mark");
        assert_eq!((marked, now.as_str()), ((0, 1), helper));
    }

    /// Only the lines right above the function were read, and `#[cfg(test)]` counted as a test.
    #[test]
    fn a_test_is_known_by_its_attributes_wherever_they_are() {
        for test in [
            "#[test]\n// slow: network\nfn load() {}\n",
            "#[test]\n\n/// Loads; then saves;\nfn load() {}\n",
            "#[tokio::test(\n    flavor = \"multi_thread\",\n)]\nasync fn load() {}\n",
            "#[test_case::test_case(1; \"one\")]\n#[test_case::test_case(2; \"two\")]\nfn load(n: u8) {}\n",
            "#[test] fn load() {}\n",
            "#[rstest]\n#[case(1)]\npub fn load(#[case] n: u8) {}\n",
        ] {
            let (marked, now) = mark(test, &["load"]).expect("mark");
            assert_eq!(marked, (1, 0), "{test}");
            let (before, function) = now.split_once("#[ignore = \"slow\"]\n").expect("mark");
            assert_eq!(format!("{before}{function}"), test);
            assert!(function.contains("fn load("), "{now}");
        }
        for other in [
            "#[cfg(test)]\nfn load() {}\n",
            "#[cfg_attr(test, inline)]\nfn load() {}\n",
            "#[test]\nfn a() {}\nfn load() {}\n",
            "#[test]\nfn a() {\n    b()\n} // end\nfn load() {}\n",
            "// #[test]\nfn load() {}\n",
        ] {
            let (marked, now) = mark(other, &["load"]).expect("mark");
            assert_eq!((marked, now.as_str()), ((0, 1), other));
        }
        let ignored = "#[test]\n#[ignore]\n// slow\nfn load() {}\n";
        assert_eq!(mark(ignored, &["load"]).expect("mark").0, (0, 0));
    }

    /// `test-discovery run` does not know the files, and then `mark` marked nothing and passed.
    #[tokio::test]
    async fn tests_without_a_file_are_not_marked_and_that_fails() {
        let report = tempfile::NamedTempFile::new().expect("report");
        let text = serde_json::json!({"total_failures": 1, "timestamp": "", "groups": [{
            "root_cause": "", "ignore_reason": "slow", "priority": 1,
            "tests": [{"name": "tests::a", "file": "unknown", "line": null, "reason": "",
                       "category": "Unknown", "duration_ms": null}]}]});
        std::fs::write(report.path(), text.to_string()).expect("report");
        let error = handle_mark(report.path(), true).await.expect_err("no file");
        assert!(error.to_string().contains("1 test(s) were not found"), "{error}");
        assert!(!marking_summary(true, 0, 0, 1).contains('✓'));
        assert!(marking_summary(true, 1, 0, 0).contains('✓'));
    }
}
