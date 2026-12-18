// CB-2132: CI-vs-Dev Profile Parity.
// Included from check_dev_ram_hygiene.rs — do NOT add inner `#!` attributes here.

/// CB-2132: CI-vs-Dev Profile Parity.
pub(crate) fn check_dev_ram_ci_parity(project_path: &Path) -> ComplianceCheck {
    let table = match load_root_cargo_manifest(project_path, CB2132_NAME) {
        ManifestLoad::Loaded { table, .. } => table,
        ManifestLoad::EarlyReturn(check) => return check,
    };
    let automation_files = collect_ci_parity_files(project_path);
    if automation_files.is_empty() {
        return skip_check(
            CB2132_NAME,
            "No CI/build automation files (.github/workflows, .github/actions, Makefile, scripts/*.sh) found",
        );
    }

    let ci_flags = scan_workflows_for_profile_debug(project_path, &automation_files);
    if !ci_flags.dev_lean && !ci_flags.test_lean {
        return pass_check(
            CB2132_NAME,
            "No CI-only CARGO_PROFILE_{DEV,TEST}_DEBUG override detected".into(),
        );
    }

    let skews = collect_ci_profile_skews(&table, &ci_flags);
    if skews.is_empty() {
        pass_check(
            CB2132_NAME,
            "CI CARGO_PROFILE_{DEV,TEST}_DEBUG overrides match lean root Cargo.toml profiles"
                .into(),
        )
    } else {
        fail_check(
            CB2132_NAME,
            format!("{}\n\nRemediation:\n{DWARF_REMEDIATION}", skews.join("; ")),
        )
    }
}

fn collect_ci_profile_skews(table: &toml::Table, ci_flags: &CiProfileDebugFlags) -> Vec<String> {
    let dev_debug = profile_debug(table, "dev");
    let test_debug = profile_debug(table, "test").or_else(|| dev_debug.clone());
    let mut skews = Vec::new();
    if ci_flags.dev_lean && !is_lean_root_debug(dev_debug.as_ref()) {
        skews.push(format!(
            "CI sets CARGO_PROFILE_DEV_DEBUG=0 ({}) while root Cargo.toml leaves [profile.dev] \
             at full DWARF",
            ci_flags.sources.join(", ")
        ));
    }
    if ci_flags.test_lean && !is_lean_root_debug(test_debug.as_ref()) {
        skews.push(format!(
            "CI sets CARGO_PROFILE_TEST_DEBUG=0 ({}) while root Cargo.toml leaves [profile.test] \
             at full DWARF",
            ci_flags.sources.join(", ")
        ));
    }
    skews
}

struct CiProfileDebugFlags {
    dev_lean: bool,
    test_lean: bool,
    sources: Vec<String>,
}

fn collect_ci_parity_files(project_path: &Path) -> Vec<PathBuf> {
    let mut files = list_workflow_files(&project_path.join(".github/workflows"));
    collect_action_files(&project_path.join(".github/actions"), &mut files);
    let makefile = project_path.join("Makefile");
    if makefile.is_file() {
        files.push(makefile);
    }
    collect_shell_scripts(&project_path.join("scripts"), &mut files);
    files.sort();
    files.dedup();
    files
}

fn is_action_yaml(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "action.yml" || n == "action.yaml")
}

fn visit_action_entry(entry: fs::DirEntry, out: &mut Vec<PathBuf>) {
    let Ok(file_type) = entry.file_type() else {
        return;
    };
    if file_type.is_symlink() {
        return;
    }
    let path = entry.path();
    if file_type.is_dir() {
        collect_action_files(&path, out);
    } else if file_type.is_file() && is_action_yaml(&path) {
        out.push(path);
    }
}

fn collect_action_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        visit_action_entry(entry, out);
    }
}

fn collect_shell_scripts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("sh") {
            out.push(path);
        }
    }
}

fn list_workflow_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext == "yml" || ext == "yaml")
        })
        .collect();
    files.sort();
    files
}

fn scan_workflows_for_profile_debug(project_path: &Path, files: &[PathBuf]) -> CiProfileDebugFlags {
    let mut flags = CiProfileDebugFlags {
        dev_lean: false,
        test_lean: false,
        sources: Vec::new(),
    };
    for path in files {
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let mut matched = false;
        for raw_line in content.lines() {
            let line = strip_yaml_comment(raw_line);
            if line_sets_lean_env(line, "CARGO_PROFILE_DEV_DEBUG") {
                flags.dev_lean = true;
                matched = true;
            }
            if line_sets_lean_env(line, "CARGO_PROFILE_TEST_DEBUG") {
                flags.test_lean = true;
                matched = true;
            }
        }
        if matched {
            let rel = path
                .strip_prefix(project_path)
                .unwrap_or(path)
                .display()
                .to_string();
            flags.sources.push(rel);
        }
    }
    flags
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum YamlQuoteState {
    Normal,
    Single,
    Double,
    DoubleEscape,
}

impl YamlQuoteState {
    fn advance(self, ch: char) -> Self {
        match (self, ch) {
            (Self::DoubleEscape, _) => Self::Double,
            (Self::Double, '\\') => Self::DoubleEscape,
            (Self::Double, '"') | (Self::Single, '\'') => Self::Normal,
            (Self::Normal, '\'') => Self::Single,
            (Self::Normal, '"') => Self::Double,
            (state, _) => state,
        }
    }
}

fn find_yaml_comment_start(trimmed: &str) -> Option<usize> {
    let mut state = YamlQuoteState::Normal;
    let mut prev_ws = true;
    for (idx, ch) in trimmed.char_indices() {
        if state == YamlQuoteState::Normal && ch == '#' && prev_ws {
            return Some(idx);
        }
        state = state.advance(ch);
        prev_ws = ch.is_whitespace();
    }
    None
}

fn strip_yaml_comment(line: &str) -> &str {
    let trimmed = line.trim();
    match find_yaml_comment_start(trimmed) {
        Some(idx) => trimmed[..idx].trim_end(),
        None => trimmed,
    }
}

fn is_ident_boundary_before(line: &str, idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = line.as_bytes()[idx - 1];
    !prev.is_ascii_alphanumeric() && prev != b'_'
}

fn strip_env_assign_op(after: &str) -> Option<&str> {
    after
        .strip_prefix(":=")
        .or_else(|| after.strip_prefix("?="))
        .or_else(|| after.strip_prefix(':'))
        .or_else(|| after.strip_prefix('='))
}

fn is_lean_env_at(line: &str, idx: usize, key_len: usize) -> bool {
    if !is_ident_boundary_before(line, idx) {
        return false;
    }
    let after = line[idx + key_len..].trim_start();
    let Some(rest) = strip_env_assign_op(after) else {
        return false;
    };
    let token = rest.split_whitespace().next().unwrap_or("");
    let value = token
        .split([';', '&', '|', ')'])
        .next()
        .unwrap_or("")
        .trim_matches(|c| c == '"' || c == '\'');
    matches!(
        value,
        "0" | "false" | "none" | "line-tables-only" | "line-directives-only"
    )
}

fn line_sets_lean_env(line: &str, key: &str) -> bool {
    line.match_indices(key)
        .any(|(idx, _)| is_lean_env_at(line, idx, key.len()))
}

#[cfg(test)]
mod yaml_comment_tests {
    use super::*;

    #[test]
    fn finds_hash_that_starts_the_line_or_follows_whitespace() {
        assert_eq!(find_yaml_comment_start("# whole line"), Some(0));
        let line = "run: cargo test # trailing";
        assert_eq!(find_yaml_comment_start(line), line.find('#'));
        assert_eq!(find_yaml_comment_start("run: cargo test"), None);
    }

    #[test]
    fn ignores_hash_glued_to_a_preceding_word() {
        assert_eq!(find_yaml_comment_start("url: http://host/a#frag"), None);
    }

    #[test]
    fn ignores_hash_inside_single_or_double_quotes() {
        let single = "k: 'a # b' # tail";
        assert_eq!(find_yaml_comment_start(single), single.rfind('#'));
        let double = r##"x: "a\"#b" # tail"##;
        assert_eq!(find_yaml_comment_start(double), double.rfind('#'));
        assert_eq!(find_yaml_comment_start(r#"k: "a # b""#), None);
    }

    #[test]
    fn strip_removes_trailing_comment_and_trims() {
        assert_eq!(strip_yaml_comment("  run: make  # build"), "run: make");
        assert_eq!(strip_yaml_comment("   # only a comment"), "");
        assert_eq!(strip_yaml_comment("  key: value  "), "key: value");
        assert_eq!(strip_yaml_comment(r##"x: "a\"#b" # tail"##), r##"x: "a\"#b""##);
    }
}
