// CB-2132: CI-vs-Dev Profile Parity.
// Included from check_dev_ram_hygiene.rs — do NOT add inner `#!` attributes here.

/// CB-2132: CI-vs-Dev Profile Parity.
pub(crate) fn check_dev_ram_ci_parity(project_path: &Path) -> ComplianceCheck {
    let table = match load_root_cargo_manifest(project_path, CB2132_NAME) {
        ManifestLoad::Loaded { table, .. } => table,
        ManifestLoad::EarlyReturn(check) => return check,
    };
    let workflow_files = list_workflow_files(&project_path.join(".github/workflows"));
    if workflow_files.is_empty() {
        return skip_check(CB2132_NAME, "No .github/workflows/*.yml files found");
    }

    let ci_flags = scan_workflows_for_profile_debug(&workflow_files);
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

fn scan_workflows_for_profile_debug(files: &[PathBuf]) -> CiProfileDebugFlags {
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
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                flags.sources.push(name.to_string());
            }
        }
    }
    flags
}

fn strip_yaml_comment(line: &str) -> &str {
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        return "";
    }
    trimmed.split(" #").next().unwrap_or(trimmed).trim()
}

fn line_sets_lean_env(line: &str, key: &str) -> bool {
    let Some(idx) = line.find(key) else {
        return false;
    };
    let after = line[idx + key.len()..].trim_start();
    let Some(rest) = after.strip_prefix(':').or_else(|| after.strip_prefix('=')) else {
        return false;
    };
    let value = rest
        .trim_start()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c| c == '"' || c == '\'');
    matches!(
        value,
        "0" | "false" | "none" | "line-tables-only" | "line-directives-only"
    )
}
