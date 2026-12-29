// Provable-contracts enforcement helper functions
// Included from check.rs — do NOT add `use` imports or `#!` attributes here.

/// Extract equation names from contract YAMLs that have preconditions or postconditions.
fn collect_contract_equation_names(contracts_dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(contracts_dir).into_iter().flatten().flatten();
    let files = entries
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "yaml"));
    let texts = files.filter_map(|path| std::fs::read_to_string(path).ok());
    texts.flat_map(|text| equations_with_conditions(&text)).collect()
}

/// The keys two spaces from the margin that have preconditions or postconditions
/// before the next such key.
fn equations_with_conditions(yaml: &str) -> Vec<String> {
    const HEADERS: [&str; 14] = [
        "equations",
        "metadata",
        "falsification_tests",
        "kani_harnesses",
        "proof_obligations",
        "qa_gate",
        "implementation",
        "enforcement",
        "version",
        "created",
        "author",
        "description",
        "references",
        "issues",
    ];
    let key_of = |line: &'_ str| {
        let is_key = line.starts_with("  ")
            && !line.starts_with("    ")
            && !line.trim().starts_with(['#', '-']);
        let name = line.trim().strip_suffix(':').filter(|_| is_key)?;
        Some(name.trim_end_matches(':').to_string())
    };
    let mut names: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    for line in yaml.lines() {
        if let Some(key) = key_of(line) {
            let is_equation = !key.contains(' ') && !HEADERS.contains(&key.as_str());
            current = is_equation.then_some(key);
        } else if matches!(line.trim(), "preconditions:" | "postconditions:") {
            names.extend(current.take());
        }
    }
    names
}

/// Resolve the contracts directory for a project.
/// Checks local `contracts/` first (if it has YAMLs), then sibling `../provable-contracts/contracts/<name>/`.
/// Tries both the directory name and the Cargo.toml package name (e.g., paiml-mcp-agent-toolkit → pmat).
fn resolve_contracts_dir(project_path: &Path) -> Option<std::path::PathBuf> {
    // Prefer sibling provable-contracts repo — contains only provable-contracts YAMLs.
    // Local contracts/ may contain pmat work contracts (different schema) that pv lint
    // cannot parse.
    let abs = std::fs::canonicalize(project_path).ok()?;
    let pv_contracts = abs.parent()?.join("provable-contracts").join("contracts");
    if pv_contracts.exists() {
        // By directory, then by package (handles paiml-mcp-agent-toolkit → pmat)
        let directory = abs.file_name()?.to_str()?.to_string();
        let names = [Some(directory), package_name_of(project_path)];
        let mut siblings = names.into_iter().flatten().map(|name| pv_contracts.join(name));
        if let Some(sibling) = siblings.find(|path| path.exists()) {
            return Some(sibling);
        }
    }
    // Fallback: local contracts/ if it has provable-contracts YAMLs
    let local = project_path.join("contracts");
    (local.exists() && has_contract_yamls(&local)).then_some(local)
}

/// The first `name = "…"` in the project's Cargo.toml.
fn package_name_of(project_path: &Path) -> Option<String> {
    let manifest = std::fs::read_to_string(project_path.join("Cargo.toml")).ok()?;
    let mut fields = manifest.lines().filter_map(|line| line.trim().split_once('='));
    let (_, name) = fields.find(|(key, _)| key.starts_with("name"))?;
    Some(name.trim().trim_matches('"').to_string())
}

/// Collect contract YAML stems from the project's contracts directory (recursive).
/// Returns a set of stems (e.g., "softmax-kernel-v1") for filtering proof-status.json.
/// Checks local `contracts/` then sibling `../provable-contracts/contracts/<project>/`.
fn collect_project_contract_stems(project_path: &Path) -> std::collections::HashSet<String> {
    let mut stems = std::collections::HashSet::new();
    if let Some(contracts_dir) = resolve_contracts_dir(project_path) {
        collect_stems_recursive(&contracts_dir, &mut stems);
    }
    stems
}

fn collect_stems_recursive(dir: &Path, stems: &mut std::collections::HashSet<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            collect_stems_recursive(&path, stems);
        } else if path.extension().is_some_and(|e| e == "yaml" || e == "yml") {
            // Skip binding files
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().contains("binding"))
            {
                continue;
            }
            if let Some(stem) = path.file_stem() {
                stems.insert(stem.to_string_lossy().into_owned());
            }
        }
    }
}


/// Detect if build.rs has contract enforcement (reads binding.yaml or contracts/)
fn detect_buildrs_enforcement(project_path: &Path) -> bool {
    // The root and the workspace members in crates/
    let crates = std::fs::read_dir(project_path.join("crates"));
    let members = crates.into_iter().flatten().flatten().map(|entry| entry.path());
    let packages = std::iter::once(project_path.to_path_buf()).chain(members);
    let mut scripts =
        packages.filter_map(|package| std::fs::read_to_string(package.join("build.rs")).ok());
    let words = ["binding", "contract", "AllImplemented"];
    scripts.any(|script| words.iter().any(|word| script.contains(word)))
}


/// Resolve binding.yaml file locations (local + sibling provable-contracts)
fn resolve_binding_files(
    contracts_dir: &Path,
    abs_path: &Path,
    project_name: &str,
) -> Vec<std::path::PathBuf> {
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for entry in walkdir::WalkDir::new(contracts_dir)
        .max_depth(3)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.path().is_file()
            && entry
                .path()
                .file_name()
                .is_some_and(|n| n.to_string_lossy().contains("binding"))
        {
            files.push(entry.path().to_path_buf());
        }
    }
    let has_implemented = files.iter().any(|f| {
        std::fs::read_to_string(f)
            .map(|c| c.contains("status: implemented"))
            .unwrap_or(false)
    });
    if files.is_empty() || !has_implemented {
        if let Some(sb) = abs_path.parent().map(|p| {
            p.join("provable-contracts")
                .join("contracts")
                .join(project_name)
                .join("binding.yaml")
        }) {
            if sb.exists() {
                files.push(sb);
            }
        }
    }
    files
}

/// Collect all fn/const/static names from Rust source files
fn collect_known_fn_names(
    project_path: &Path,
) -> Option<std::collections::HashSet<String>> {
    let src_dir = project_path.join("src");
    let crates_dir = project_path.join("crates");
    let mut search_dirs: Vec<std::path::PathBuf> = Vec::new();
    // Search both src/ and crates/*/src/ — workspaces have both
    if src_dir.exists() {
        search_dirs.push(src_dir);
    }
    if crates_dir.exists() {
        for entry in std::fs::read_dir(&crates_dir).into_iter().flatten().flatten() {
            let s = entry.path().join("src");
            if s.exists() {
                search_dirs.push(s);
            }
        }
    }
    if search_dirs.is_empty() {
        return None;
    }

    let mut known = std::collections::HashSet::new();
    for sdir in &search_dirs {
        for entry in walkdir::WalkDir::new(sdir)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.path().extension().is_none_or(|e| e != "rs") {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(entry.path()) {
                extract_names_from_source(&content, &mut known);
            }
        }
    }
    Some(known)
}

/// Extract fn/const/static names from a single Rust source file
fn extract_names_from_source(content: &str, names: &mut std::collections::HashSet<String>) {
    // All variants of visibility/async/unsafe/const
    const FUNCTIONS: [&str; 12] = [
        "pub fn ",
        "fn ",
        "pub async fn ",
        "pub(crate) fn ",
        "async fn ",
        "unsafe fn ",
        "pub unsafe fn ",
        "pub(crate) unsafe fn ",
        "pub(crate) async fn ",
        "pub const unsafe fn ",
        "const fn ",
        "pub const fn ",
    ];
    const VALUES: [&str; 5] = [
        "pub const ",
        "pub(crate) const ",
        "const ",
        "pub static ",
        "static ",
    ];
    let name_after = |line: &str, starts: &[&str], end: char| {
        let rest = starts.iter().find_map(|start| line.strip_prefix(start))?;
        let name = rest.split(end).next()?.trim();
        let is_name = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        is_name.then(|| name.to_string())
    };
    for line in content.lines().map(str::trim) {
        names.extend(name_after(line, &FUNCTIONS, '('));
        names.extend(name_after(line, &VALUES, ':'));
    }
}

/// Cross-reference binding entries against known fn names
fn cross_reference_bindings(
    entries: &[(String, String)],
    known_fns: &std::collections::HashSet<String>,
) -> (usize, usize, usize, Vec<String>) {
    let total = entries.len();
    let mut missing = Vec::new();
    let mut verified = 0usize;
    let mut seen = std::collections::HashSet::new();
    for (func, _) in entries {
        if !seen.insert(func.clone()) {
            continue;
        }
        if known_fns.contains(func.as_str()) {
            verified += 1;
        } else if missing.len() < 5 {
            missing.push(func.clone());
        }
    }
    (total, seen.len(), verified, missing)
}

/// Parse binding entries from a binding.yaml file content
fn parse_binding_entries(
    content: &str,
    path: &Path,
    contracts_dir: &Path,
    entries: &mut Vec<(String, String)>,
) {
    let file = path.strip_prefix(contracts_dir).unwrap_or(path);
    let mut function: Option<&str> = None;
    let mut status: Option<&str> = None;
    // A blank line or the next contract ends an entry, and so does the end of the file.
    for line in content.lines().map(str::trim).chain([""]) {
        if let Some(value) = line.strip_prefix("function:") {
            // The bare name, without `Type::`
            function = value.trim().trim_matches('"').rsplit("::").next();
        } else if let Some(value) = line.strip_prefix("status:") {
            status = Some(value.trim());
        } else if line.starts_with("- contract:") || line.is_empty() {
            let found = function.take().filter(|name| !name.is_empty());
            if let (Some(name), Some("implemented")) = (found, status.take()) {
                entries.push((name.to_string(), file.display().to_string()));
            }
        }
    }
}


fn count_contract_test_refs(project_path: &Path) -> (usize, usize, usize) {
    let is_test = |name: &String| name.starts_with("test_") || name.starts_with("prop_");
    let entries = std::fs::read_dir(project_path.join("contracts"));
    let paths = entries.into_iter().flatten().flatten().map(|entry| entry.path());
    let yamls = paths.filter(|path| path.extension().is_some_and(|e| e == "yaml" || e == "yml"));
    let refs: Vec<String> = yamls
        .flat_map(|path| identifiers_after(&path, &["test:"]))
        .filter(is_test)
        .collect();
    if refs.is_empty() {
        return (0, 0, 0);
    }

    let files = test_source_directories(project_path)
        .into_iter()
        .flat_map(|dir| walkdir::WalkDir::new(dir).into_iter().flatten())
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "rs"));
    let tests: std::collections::HashSet<String> = files
        .flat_map(|entry| identifiers_after(entry.path(), &["fn test_", "fn prop_"]))
        .collect();

    let existing = refs.iter().filter(|name| tests.contains(*name)).count();
    (refs.len(), existing, refs.len() - existing)
}

/// `src/`, `tests/`, `crates/`, and the same of each workspace member at the root.
fn test_source_directories(project_path: &Path) -> Vec<std::path::PathBuf> {
    let known = ["src", "tests", "crates"];
    let mut dirs: Vec<_> = known.iter().map(|dir| project_path.join(dir)).collect();
    let entries = std::fs::read_dir(project_path).into_iter().flatten().flatten();
    let is_member = |path: &std::path::PathBuf| {
        let name = file_name_of(path);
        path.join("Cargo.toml").exists() && !known.contains(&name.as_str()) && name != "contracts"
    };
    for member in entries.map(|entry| entry.path()).filter(is_member) {
        dirs.extend([member.join("src"), member.join("tests")]);
    }
    dirs
}

/// The identifier after the first marker in each line of a file. The part of a marker
/// after its last space belongs to the identifier.
fn identifiers_after(file: &Path, markers: &[&str]) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let identifier = |line: &str| {
        let after = markers.iter().find_map(|marker| {
            let start = marker.rfind(' ').map_or(marker.len(), |space| space + 1);
            line.find(marker).map(|at| &line[at + start..])
        })?;
        let word = after.trim().trim_matches('"');
        let word = word.split(|c: char| !c.is_alphanumeric() && c != '_').next()?;
        (!word.is_empty()).then(|| word.to_string())
    };
    text.lines().filter_map(identifier).collect()
}

