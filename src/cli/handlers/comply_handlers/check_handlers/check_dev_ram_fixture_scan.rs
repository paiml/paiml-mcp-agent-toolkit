// CB-2133: Test Fixture Memory Hygiene scanner.
// Included from check_dev_ram_hygiene.rs — do NOT add inner `#!` attributes here.

const CB2133_ALLOW_MARKER: &str = "// cb-2133-allow:";

/// CB-2133: Test Fixture Memory Hygiene.
///
/// Emits `CheckStatus::Fail` when any single `#[test]` allocates an extreme
/// fixture (`vec![...; >= 16_000_000]` or prod-scale model config
/// `vocab_size >= 10_000` + `hidden_dim >= 1024`) without an explicit
/// `// cb-2133-allow: <reason>` justification. Emits `CheckStatus::Warn` for
/// moderate repeated fixtures (`>= 3` tests/file at `>= 1_000_000`, uncached
/// corpus/model builders without `LazyLock`/`OnceLock`, or `read_dir` on a
/// repo parent outside `tempfile::tempdir()`).
pub(crate) fn check_dev_ram_fixture_hygiene(project_path: &Path) -> ComplianceCheck {
    let manifest_path = project_path.join("Cargo.toml");
    if !manifest_path.is_file() {
        return skip_check(CB2133_NAME, "No Cargo.toml found (not a Rust project)");
    }
    let table = match read_cargo_manifest_table(&manifest_path, CB2133_NAME) {
        Ok(t) => t,
        Err(check) => return check,
    };
    let scan_roots = collect_fixture_scan_roots(project_path, &table);
    let mut rs_files = Vec::new();
    for root in &scan_roots {
        collect_rs_files(root, &mut rs_files);
    }
    rs_files.sort();
    rs_files.dedup();

    let mut hard_failures = Vec::new();
    let mut warnings = Vec::new();
    for path in &rs_files {
        scan_file_for_fixture_hygiene(project_path, path, &mut hard_failures, &mut warnings);
    }

    build_fixture_hygiene_result(rs_files.len(), &hard_failures, &warnings)
}

fn build_fixture_hygiene_result(
    file_count: usize,
    hard_failures: &[String],
    warnings: &[String],
) -> ComplianceCheck {
    if !hard_failures.is_empty() {
        let mut details = hard_failures.join("; ");
        if !warnings.is_empty() {
            details.push_str(&format!("; warnings: {}", warnings.join("; ")));
        }
        return fail_check(
            CB2133_NAME,
            format!(
                "{} extreme test allocation failure(s): {details}\n\nRemediation: shrink \
                 synthetic test model dimensions (e.g., vocab_size <= 256, hidden_dim <= 64), \
                 share read-only fixtures via `std::sync::LazyLock`, or document \
                 `// cb-2133-allow: <reason>` on the test.",
                hard_failures.len()
            ),
        );
    }
    if !warnings.is_empty() {
        return ComplianceCheck {
            name: CB2133_NAME.to_string(),
            status: CheckStatus::Warn,
            message: format!(
                "{} test memory hygiene finding(s): {}\n\nRemediation: share read-only test \
                 fixtures via `std::sync::LazyLock`/`OnceLock` and confine filesystem scans to \
                 `tempfile::tempdir()`.",
                warnings.len(),
                warnings.join("; ")
            ),
            severity: Severity::Warning,
        };
    }
    pass_check(
        CB2133_NAME,
        format!(
            "Scanned {file_count} Rust source/test file(s): no extreme single-test allocations, \
             repeated uncached heavy fixtures, or unbounded parent-dir scans"
        ),
    )
}

fn read_cargo_manifest_table(
    manifest_path: &Path,
    check_name: &str,
) -> Result<toml::Table, ComplianceCheck> {
    let raw = fs::read_to_string(manifest_path)
        .map_err(|e| fail_check(check_name, format!("Failed to read Cargo.toml: {e}")))?;
    raw.parse::<toml::Table>()
        .map_err(|e| fail_check(check_name, format!("Failed to parse Cargo.toml: {e}")))
}

fn collect_fixture_scan_roots(project_path: &Path, table: &toml::Table) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for sub in ["src", "tests"] {
        let dir = project_path.join(sub);
        if dir.is_dir() {
            roots.push(dir);
        }
    }
    for member in resolve_workspace_members(project_path, table) {
        for sub in ["src", "tests"] {
            let dir = member.join(sub);
            if dir.is_dir() {
                roots.push(dir);
            }
        }
    }
    roots
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.')
            || matches!(name, "target" | "vendor" | "node_modules" | "fixtures")
        {
            continue;
        }
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn passes_fixture_prefilter(content: &str) -> bool {
    content.contains("vec![")
        || content.contains("read_dir")
        || content.contains("vocab_size")
        || content.contains("n_vocab")
        || content.contains("ContractIndex::")
        || content.contains("CrossProjectIndex::")
        || content.contains("ModelConfig")
        || content.contains("test_index(")
}

fn is_integration_test_path(project_path: &Path, file_path: &Path) -> bool {
    let rel = file_path.strip_prefix(project_path).unwrap_or(file_path);
    rel.components().any(|c| c.as_os_str() == "tests")
        || file_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with("_tests.rs") || n.starts_with("tests_"))
}

fn read_and_parse_fixture_file(file_path: &Path) -> Result<Option<(String, syn::File)>, String> {
    let content =
        fs::read_to_string(file_path).map_err(|err| format!("failed to read file ({err})"))?;
    if !passes_fixture_prefilter(&content) {
        return Ok(None);
    }
    let ast =
        syn::parse_file(&content).map_err(|err| format!("failed to parse Rust AST ({err})"))?;
    Ok(Some((content, ast)))
}

fn scan_file_for_fixture_hygiene(
    project_path: &Path,
    file_path: &Path,
    hard_failures: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let rel = file_path
        .strip_prefix(project_path)
        .unwrap_or(file_path)
        .display()
        .to_string();
    let (content, ast) = match read_and_parse_fixture_file(file_path) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => return,
        Err(reason) => {
            warnings.push(format!("{rel}: {reason}"));
            return;
        }
    };
    let in_test_file = is_integration_test_path(project_path, file_path);
    let has_once_cache = file_uses_once_cache(&ast);

    let mut summary = FileFixtureSummary::default();
    walk_items_for_fixtures(&ast.items, &content, in_test_file, &mut summary);
    append_file_fixture_findings(&rel, has_once_cache, &summary, hard_failures, warnings);
}

fn append_file_fixture_findings(
    rel: &str,
    has_once_cache: bool,
    summary: &FileFixtureSummary,
    hard_failures: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    for (fn_name, reason) in &summary.extreme_tests {
        hard_failures.push(format!("{rel}::{fn_name}: {reason}"));
    }
    if summary.large_vec_tests >= MIN_REPEATED_HEAVY_TESTS {
        warnings.push(format!(
            "{rel}: {} separate #[test] functions allocate `vec![...; >= 1_000_000]` (share via LazyLock)",
            summary.large_vec_tests
        ));
    }
    if !has_once_cache && summary.heavy_builder_tests >= MIN_REPEATED_HEAVY_TESTS {
        warnings.push(format!(
            "{rel}: {} separate #[test] functions construct uncached corpus/model fixtures without LazyLock/OnceLock",
            summary.heavy_builder_tests
        ));
    }
    for fn_name in &summary.parent_read_dir_fns {
        warnings.push(format!(
            "{rel}::{fn_name}: calls `read_dir` on repo/workspace parent outside `tempfile::tempdir()`"
        ));
    }
}

#[derive(Default)]
struct FileFixtureSummary {
    extreme_tests: Vec<(String, String)>,
    large_vec_tests: usize,
    heavy_builder_tests: usize,
    parent_read_dir_fns: Vec<String>,
}

fn walk_mod_item_for_fixtures(
    item_mod: &syn::ItemMod,
    content: &str,
    in_test_scope: bool,
    summary: &mut FileFixtureSummary,
) {
    let child_test_scope = in_test_scope || has_cfg_test_attr(&item_mod.attrs);
    if let Some((_, child_items)) = &item_mod.content {
        walk_items_for_fixtures(child_items, content, child_test_scope, summary);
    }
}

fn scan_fn_item_for_fixtures(
    item_fn: &syn::ItemFn,
    content: &str,
    in_test_scope: bool,
    summary: &mut FileFixtureSummary,
) {
    let is_test = has_test_attr(&item_fn.attrs);
    if !in_test_scope && !is_test {
        return;
    }
    let fn_name = item_fn.sig.ident.to_string();
    let mut body_scan = FnBodyScanner::default();
    syn::visit::visit_block(&mut body_scan, &item_fn.block);

    record_test_allocations(content, &fn_name, &body_scan, summary);
    if body_scan.has_parent_read_dir && !body_scan.uses_tempdir {
        summary.parent_read_dir_fns.push(fn_name);
    }
}

fn walk_items_for_fixtures(
    items: &[syn::Item],
    content: &str,
    in_test_scope: bool,
    summary: &mut FileFixtureSummary,
) {
    for item in items {
        match item {
            syn::Item::Mod(item_mod) => {
                walk_mod_item_for_fixtures(item_mod, content, in_test_scope, summary);
            }
            syn::Item::Fn(item_fn) => {
                scan_fn_item_for_fixtures(item_fn, content, in_test_scope, summary);
            }
            _ => {}
        }
    }
}

fn record_test_allocations(
    content: &str,
    fn_name: &str,
    body_scan: &FnBodyScanner,
    summary: &mut FileFixtureSummary,
) {
    let allowed = fn_has_cb2133_allow(content, fn_name);
    if !allowed {
        if body_scan.max_vec_elements >= EXTREME_SINGLE_TEST_VEC_ELEMENTS {
            summary.extreme_tests.push((
                fn_name.to_string(),
                format!(
                    "allocates `vec![...; {}]` (>= {EXTREME_SINGLE_TEST_VEC_ELEMENTS} elements) \
                     without `{CB2133_ALLOW_MARKER}`",
                    body_scan.max_vec_elements
                ),
            ));
        } else if body_scan.has_prod_model_config() {
            summary.extreme_tests.push((
                fn_name.to_string(),
                format!(
                    "constructs prod-scale synthetic model config (vocab_size >= \
                     {PROD_SCALE_VOCAB_SIZE}, hidden_dim >= {PROD_SCALE_HIDDEN_DIM}) without \
                     `{CB2133_ALLOW_MARKER}`"
                ),
            ));
        }
    }
    if !allowed && body_scan.max_vec_elements >= MIN_LARGE_VEC_ELEMENTS {
        summary.large_vec_tests += 1;
    }
    if body_scan.has_heavy_builder && !body_scan.uses_tempdir {
        summary.heavy_builder_tests += 1;
    }
}

fn fn_has_cb2133_allow(content: &str, fn_name: &str) -> bool {
    let lines: Vec<&str> = content.lines().collect();
    let needle = format!("fn {fn_name}");
    for (idx, line) in lines.iter().enumerate() {
        if !line_declares_fn(line, &needle) {
            continue;
        }
        if lines_above_have_allow(&lines, idx) || fn_body_has_allow(&lines, idx) {
            return true;
        }
    }
    false
}

fn line_declares_fn(line: &str, needle: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") {
        return false;
    }
    let Some(pos) = line.find(needle) else {
        return false;
    };
    let before_ok = pos == 0
        || line[..pos]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
    let after_ok = line[pos + needle.len()..]
        .chars()
        .next()
        .is_some_and(|c| c == '(' || c == '<' || c.is_whitespace());
    before_ok && after_ok
}

fn lines_above_have_allow(lines: &[&str], fn_idx: usize) -> bool {
    let start = fn_idx.saturating_sub(8);
    for i in (start..fn_idx).rev() {
        let trimmed = lines[i].trim();
        if trimmed.contains(CB2133_ALLOW_MARKER) {
            return true;
        }
        if trimmed.ends_with('}') || trimmed.ends_with(';') {
            break;
        }
    }
    false
}

fn fn_body_has_allow(lines: &[&str], fn_idx: usize) -> bool {
    let mut depth: i32 = 0;
    let mut saw_open = false;
    for line in &lines[fn_idx..] {
        if line.contains(CB2133_ALLOW_MARKER) {
            return true;
        }
        let code_part = line.split("//").next().unwrap_or(line);
        for ch in code_part.chars() {
            if ch == '{' {
                depth += 1;
                saw_open = true;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        if saw_open && depth <= 0 {
            break;
        }
    }
    false
}
