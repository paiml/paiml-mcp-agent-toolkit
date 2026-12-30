#![cfg_attr(coverage_nightly, coverage(off))]
//! Extended Lean 4 Compliance Checks (CB-1054 to CB-1059) and `--verify-lean`.
//!
//! - CB-1054: `autoImplicit = false` and `relaxedAutoImplicit = false` required in `[leanOptions]`
//! - CB-1055: `lean-toolchain` version pin and `lake-manifest.json` lockfile present
//! - CB-1056: Reservoir metadata (`license`, `description`, `keywords`, `homepage`) on standalone Lean repos or `[lean] reservoir = true`
//! - CB-1057: `.lake` build cache ignored in `.gitignore` on standalone Lean repos
//! - CB-1058: Custom `axiom` declarations accounted for in `Axioms.lean` (standalone repos or when `Axioms.lean` exists)
//! - CB-1059: Blanket `import Mathlib` flagged in favor of targeted `import Mathlib.<Module>`
//! - `--verify-lean`: runs `lake build` per discovered package with a fail-fast Mathlib cache guard

use super::lean_best_practices::walkdir_lean_files;
use super::types::*;
use crate::services::lean_text::strip_lean_comments_and_strings;
use crate::services::lean_workspace::{LeanPackage, LeanWorkspace};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

/// CB-1054: Require `autoImplicit = false` and `relaxedAutoImplicit = false`
/// on every discovered Lean package (both root and embedded sub-packages).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1054_auto_implicit(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let mut violations = Vec::new();
    for pkg in &ws.packages {
        let file = pkg.manifest_path.display().to_string();
        if pkg.lean_options.auto_implicit != Some(false) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1054".to_string(),
                file: file.clone(),
                line: 1,
                description: "Missing or enabled `autoImplicit` in [leanOptions] (set `autoImplicit = false`)".to_string(),
                severity: Severity::Error,
            });
        }
        if pkg.lean_options.relaxed_auto_implicit != Some(false) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1054".to_string(),
                file,
                line: 1,
                description: "Missing or enabled `relaxedAutoImplicit` in [leanOptions] (set `relaxedAutoImplicit = false`)".to_string(),
                severity: Severity::Error,
            });
        }
    }
    violations
}

/// CB-1055: Require pinned `lean-toolchain` and `lake-manifest.json` per Lean package.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1055_toolchain_and_manifest(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let mut violations = Vec::new();
    for pkg in &ws.packages {
        let file = pkg.manifest_path.display().to_string();
        if pkg.toolchain.is_none() {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1055".to_string(),
                file: file.clone(),
                line: 1,
                description: "Missing or empty `lean-toolchain` version pin".to_string(),
                severity: Severity::Warning,
            });
        }
        if !pkg.has_lake_manifest {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1055".to_string(),
                file,
                line: 1,
                description: "Missing `lake-manifest.json` dependency lockfile".to_string(),
                severity: Severity::Warning,
            });
        }
    }
    violations
}

fn has_lean_reservoir_opt_in(project_path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(project_path.join(".pmat.toml")) else {
        return false;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&content) else {
        return false;
    };
    val.get("lean")
        .and_then(|l| l.get("reservoir"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false)
}

fn check_pkg_reservoir_fields(pkg: &LeanPackage, out: &mut Vec<CbPatternViolation>) {
    if !pkg.is_toml {
        return;
    }
    let file = pkg.manifest_path.display().to_string();
    let missing = [
        (pkg.reservoir.license.is_none(), "license"),
        (pkg.reservoir.description.is_none(), "description"),
        (pkg.reservoir.keywords.is_empty(), "keywords"),
        (pkg.reservoir.homepage.is_none(), "homepage"),
    ];
    for (is_missing, field) in missing {
        if is_missing {
            out.push(CbPatternViolation {
                pattern_id: "CB-1056".to_string(),
                file: file.clone(),
                line: 1,
                description: format!("Missing Reservoir metadata field `{field}` in lakefile.toml"),
                severity: Severity::Warning,
            });
        }
    }
}

/// CB-1056: Require Reservoir metadata on standalone root Lean repos or when
/// `[lean] reservoir = true` is configured in `.pmat.toml`.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1056_reservoir_metadata(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let opt_in = has_lean_reservoir_opt_in(project_path);
    let standalone = ws.is_standalone_lean_repo() && !project_path.join("Cargo.toml").exists();
    let mut violations = Vec::new();
    for pkg in &ws.packages {
        if (standalone && pkg.is_root) || opt_in {
            check_pkg_reservoir_fields(pkg, &mut violations);
        }
    }
    violations
}

fn strip_lake_prefix(pat: &str) -> &str {
    let p = pat.strip_prefix('/').unwrap_or(pat);
    let p = p.strip_prefix("**/").unwrap_or(p);
    p.strip_prefix('/').unwrap_or(p)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LakeIgnoreState {
    None,
    Dir,
    Glob,
}

fn classify_lake_pattern(pat: &str) -> Option<LakeIgnoreState> {
    let p = strip_lake_prefix(pat);
    match p {
        ".lake" | ".lake/" => Some(LakeIgnoreState::Dir),
        ".lake/*" | ".lake/**" => Some(LakeIgnoreState::Glob),
        _ => None,
    }
}

fn is_lake_subpath(pat: &str) -> bool {
    let p = strip_lake_prefix(pat);
    p == ".lake" || p.starts_with(".lake/")
}

fn is_global_unignore(neg: &str) -> bool {
    let norm = strip_lake_prefix(neg.trim_end_matches('/'));
    matches!(norm, "*" | "**" | "**/*" | ".*" | ".lake*")
}

fn clears_lake_ignore(neg: &str, state: LakeIgnoreState) -> bool {
    if classify_lake_pattern(neg).is_some() || is_global_unignore(neg) {
        return true;
    }
    let norm = strip_lake_prefix(neg).trim_end_matches('/');
    state == LakeIgnoreState::Glob
        && (is_lake_subpath(neg) || neg.ends_with(".olean") || matches!(norm, "build" | "packages"))
}

fn upgrade_lake_state(state: LakeIgnoreState, pat: &str) -> LakeIgnoreState {
    let Some(next) = classify_lake_pattern(pat) else {
        return state;
    };
    if next == LakeIgnoreState::Dir || state != LakeIgnoreState::Dir {
        next
    } else {
        state
    }
}

fn apply_gitignore_line(line: &str, state: LakeIgnoreState) -> LakeIgnoreState {
    let t = line.trim_end_matches([' ', '\r']);
    if t.is_empty() || t.starts_with('#') {
        return state;
    }
    if let Some(neg) = t.strip_prefix('!') {
        return if clears_lake_ignore(neg, state) {
            LakeIgnoreState::None
        } else {
            state
        };
    }
    upgrade_lake_state(state, t)
}

fn gitignore_ignores_lake(content: &str) -> bool {
    let state = content.lines().fold(LakeIgnoreState::None, |s, line| {
        apply_gitignore_line(line, s)
    });
    state != LakeIgnoreState::None
}

/// CB-1057: Ensure `.lake` build artifacts are ignored in `.gitignore` on standalone Lean repos.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1057_lake_build_hygiene(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    if !ws.is_standalone_lean_repo() {
        return Vec::new();
    }
    let gitignore_path = project_path.join(".gitignore");
    let ignores_lake = fs::read_to_string(&gitignore_path)
        .ok()
        .is_some_and(|content| gitignore_ignores_lake(&content));
    if ignores_lake {
        return Vec::new();
    }
    vec![CbPatternViolation {
        pattern_id: "CB-1057".to_string(),
        file: gitignore_path.display().to_string(),
        line: 1,
        description: "Standalone Lean repo `.gitignore` does not ignore `.lake` build directory"
            .to_string(),
        severity: Severity::Warning,
    }]
}

fn flush_cur_tok(cur: &mut String, line_no: usize, tokens: &mut Vec<(usize, String)>) {
    if !cur.is_empty() {
        tokens.push((line_no, std::mem::take(cur)));
    }
}

fn step_lean_token_char(
    ch: char,
    line_no: usize,
    in_guil: &mut bool,
    cur: &mut String,
    tokens: &mut Vec<(usize, String)>,
) {
    if *in_guil {
        cur.push(ch);
        *in_guil = ch != '»';
        return;
    }
    if ch == '«' {
        if !cur.ends_with('.') {
            flush_cur_tok(cur, line_no, tokens);
        }
        *in_guil = true;
        cur.push(ch);
    } else if ch.is_whitespace() || matches!(ch, ';' | ')' | '}') {
        flush_cur_tok(cur, line_no, tokens);
    } else if ch == ']' {
        cur.push(ch);
        flush_cur_tok(cur, line_no, tokens);
    } else {
        cur.push(ch);
    }
}

fn push_lean_tokens_from_line(code: &str, line_no: usize, tokens: &mut Vec<(usize, String)>) {
    let mut cur = String::new();
    let mut in_guil = false;
    for ch in code.chars() {
        step_lean_token_char(ch, line_no, &mut in_guil, &mut cur, tokens);
    }
    flush_cur_tok(&mut cur, line_no, tokens);
}

fn tokenize_lean_code(content: &str) -> Vec<(usize, String)> {
    let mut depth = 0i32;
    let mut tokens = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let code = strip_lean_comments_and_strings(line, &mut depth);
        push_lean_tokens_from_line(&code, idx + 1, &mut tokens);
    }
    tokens
}

fn truncate_outside_guillemets(raw: &str) -> &str {
    let mut in_guil = false;
    for (idx, ch) in raw.char_indices() {
        if ch == '«' {
            in_guil = true;
        } else if ch == '»' {
            in_guil = false;
        } else if !in_guil && matches!(ch, ':' | '(' | '{' | '[' | '<' | '⦃') {
            return &raw[..idx];
        }
    }
    raw
}

fn last_dot_segment_outside_guillemets(s: &str) -> &str {
    let mut in_guil = false;
    let mut last_dot = None;
    for (idx, ch) in s.char_indices() {
        if ch == '«' {
            in_guil = true;
        } else if ch == '»' {
            in_guil = false;
        } else if !in_guil && ch == '.' {
            last_dot = Some(idx);
        }
    }
    last_dot.map_or(s, |pos| &s[pos + 1..])
}

fn clean_axiom_ident(raw: &str) -> Option<String> {
    let head = truncate_outside_guillemets(raw).trim_end_matches('.');
    let seg = last_dot_segment_outside_guillemets(head);
    let unescaped = seg.trim_matches(['«', '»']);
    (!unescaped.is_empty()).then(|| unescaped.to_string())
}

fn collect_declared_axioms(content: &str) -> Vec<(usize, String)> {
    let tokens = tokenize_lean_code(content);
    let mut out = Vec::new();
    for pair in tokens.windows(2) {
        if pair[0].1 == "axiom" {
            if let Some(name) = clean_axiom_ident(&pair[1].1) {
                out.push((pair[0].0, name));
            }
        }
    }
    out
}

fn insert_guillemet_idents(code: &str, words: &mut BTreeSet<String>) {
    let mut rest = code;
    while let Some(open) = rest.find('«') {
        let after = &rest[open + '«'.len_utf8()..];
        let Some(close) = after.find('»') else {
            break;
        };
        if close > 0 {
            words.insert(after[..close].to_string());
        }
        rest = &after[close + '»'.len_utf8()..];
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AxiomsScanMode {
    Body,
    ExpectOne,
    ExpectEndLine(usize),
    Open,
}

fn step_axioms_char(
    ch: char,
    line_no: usize,
    in_guil: &mut bool,
    cur: &mut String,
    tokens: &mut Vec<(usize, String)>,
) {
    if *in_guil {
        cur.push(ch);
        *in_guil = ch != '»';
        return;
    }
    if ch == '«' {
        *in_guil = true;
        cur.push(ch);
    } else if ch == ';' {
        flush_cur_tok(cur, line_no, tokens);
        tokens.push((line_no, ";".to_string()));
    } else if ch.is_whitespace() {
        flush_cur_tok(cur, line_no, tokens);
    } else {
        cur.push(ch);
    }
}

fn tokenize_axioms_code(content: &str) -> Vec<(usize, String)> {
    let mut depth = 0i32;
    let mut tokens = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let code = strip_lean_comments_and_strings(line, &mut depth);
        let mut cur = String::new();
        let mut in_guil = false;
        for ch in code.chars() {
            step_axioms_char(ch, idx + 1, &mut in_guil, &mut cur, &mut tokens);
        }
        flush_cur_tok(&mut cur, idx + 1, &mut tokens);
    }
    tokens
}

fn is_axioms_decl_or_cmd(tok: &str) -> bool {
    tok.starts_with('#')
        || tok.starts_with("@[")
        || matches!(
            tok,
            "axiom"
                | "theorem"
                | "def"
                | "lemma"
                | "example"
                | "structure"
                | "inductive"
                | "class"
                | "instance"
                | "abbrev"
                | "opaque"
                | "attribute"
                | "section"
                | "universe"
                | "variable"
                | "set_option"
        )
}

fn is_axioms_mod(tok: &str) -> bool {
    matches!(tok, "public" | "private" | "meta" | "scoped")
}

fn is_axioms_directive_head(tok: &str) -> bool {
    matches!(tok, "import" | "open" | "namespace" | "end")
}

fn is_mod_before_directive(tok: &str, next: Option<&str>) -> bool {
    is_axioms_mod(tok) && next.is_some_and(|n| is_axioms_directive_head(n) || is_axioms_mod(n))
}

fn emit_axioms_word_tok(tok: &str, words: &mut BTreeSet<String>) {
    insert_guillemet_idents(tok, words);
    for part in
        tok.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '\'' | '?' | '!' | '′'))
    {
        if !part.is_empty() {
            words.insert(part.to_string());
        }
    }
}

fn step_axioms_body_tok(
    tok: &str,
    next: Option<&str>,
    line_no: usize,
    mode: &mut AxiomsScanMode,
    words: &mut BTreeSet<String>,
) {
    if matches!(tok, "import" | "namespace") {
        *mode = AxiomsScanMode::ExpectOne;
    } else if tok == "open" {
        *mode = AxiomsScanMode::Open;
    } else if tok == "end" {
        *mode = AxiomsScanMode::ExpectEndLine(line_no);
    } else if !is_mod_before_directive(tok, next) {
        emit_axioms_word_tok(tok, words);
    }
}

fn step_axioms_open_mode(tok: &str, next: Option<&str>, mode: &mut AxiomsScanMode) -> bool {
    if tok == "in" {
        *mode = AxiomsScanMode::Body;
        return true;
    }
    let exits = is_axioms_decl_or_cmd(tok)
        || is_axioms_directive_head(tok)
        || is_mod_before_directive(tok, next);
    if exits {
        *mode = AxiomsScanMode::Body;
    }
    !exits
}

fn step_axioms_non_body(
    tok: &str,
    next: Option<&str>,
    line_no: usize,
    mode: &mut AxiomsScanMode,
) -> bool {
    if *mode == AxiomsScanMode::ExpectOne {
        if !matches!(tok, "all" | "scoped" | "hiding" | "renaming") {
            *mode = AxiomsScanMode::Body;
        }
        return true;
    }
    if let AxiomsScanMode::ExpectEndLine(end_line) = *mode {
        *mode = AxiomsScanMode::Body;
        return line_no == end_line
            && !is_axioms_decl_or_cmd(tok)
            && !is_axioms_directive_head(tok);
    }
    if *mode == AxiomsScanMode::Open {
        return step_axioms_open_mode(tok, next, mode);
    }
    false
}

fn extract_words_from_axioms_file(path: &Path, words: &mut BTreeSet<String>) {
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    let tokens = tokenize_axioms_code(&content);
    let mut mode = AxiomsScanMode::Body;
    for (idx, (line_no, tok)) in tokens.iter().enumerate() {
        if tok == ";" {
            mode = AxiomsScanMode::Body;
            continue;
        }
        let next = tokens.get(idx + 1).map(|(_, t)| t.as_str());
        if step_axioms_non_body(tok, next, *line_no, &mut mode) {
            continue;
        }
        step_axioms_body_tok(tok, next, *line_no, &mut mode, words);
    }
}

fn check_file_axioms(
    path: &Path,
    documented_words: &BTreeSet<String>,
    out: &mut Vec<CbPatternViolation>,
) {
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    for (line, name) in collect_declared_axioms(&content) {
        if !documented_words.contains(name.as_str()) {
            out.push(CbPatternViolation {
                pattern_id: "CB-1058".to_string(),
                file: path.display().to_string(),
                line,
                description: format!("Custom axiom `{name}` is not accounted for in `Axioms.lean`"),
                severity: Severity::Warning,
            });
        }
    }
}

fn scope_dir_for(path: &Path, ws: &LeanWorkspace) -> std::path::PathBuf {
    ws.packages
        .iter()
        .filter(|pkg| path.starts_with(&pkg.dir))
        .max_by_key(|pkg| pkg.dir.components().count())
        .map(|pkg| pkg.dir.clone())
        .or_else(|| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| ws.root.clone())
}

fn documented_by_scope(
    ws: &LeanWorkspace,
    axioms_files: &[&std::path::PathBuf],
) -> std::collections::BTreeMap<std::path::PathBuf, BTreeSet<String>> {
    let mut by_scope: std::collections::BTreeMap<std::path::PathBuf, BTreeSet<String>> =
        std::collections::BTreeMap::new();
    for path in axioms_files {
        let scope = scope_dir_for(path, ws);
        let words = by_scope.entry(scope).or_default();
        extract_words_from_axioms_file(path, words);
    }
    by_scope
}

/// CB-1058: Verify custom `axiom` declarations are accounted for in `Axioms.lean`
/// (scoped to standalone root Lean repos or packages that have an `Axioms.lean` manifest).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1058_axioms_bijection(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    let mut files = walkdir_lean_files(project_path);
    files.sort();
    let axioms_files: Vec<&std::path::PathBuf> = files
        .iter()
        .filter(|p| p.file_name().and_then(|n| n.to_str()) == Some("Axioms.lean"))
        .collect();
    let standalone = ws.is_standalone_lean_repo();
    if !standalone && axioms_files.is_empty() {
        return Vec::new();
    }
    let axioms_set: BTreeSet<&Path> = axioms_files.iter().map(|p| p.as_path()).collect();
    let by_scope = documented_by_scope(&ws, &axioms_files);
    let empty_words = BTreeSet::new();
    let mut violations = Vec::new();
    for path in &files {
        if axioms_set.contains(path.as_path()) {
            continue;
        }
        let scope = scope_dir_for(path, &ws);
        if let Some(words) = by_scope.get(&scope) {
            check_file_axioms(path, words, &mut violations);
        } else if standalone {
            check_file_axioms(path, &empty_words, &mut violations);
        }
    }
    violations
}

fn find_blanket_mathlib_lines(content: &str) -> Vec<usize> {
    let tokens = tokenize_lean_code(content);
    let mut lines = Vec::new();
    for i in 0..tokens.len() {
        if tokens[i].1 != "import" {
            continue;
        }
        let next_idx = if tokens.get(i + 1).is_some_and(|(_, t)| t == "all") {
            i + 2
        } else {
            i + 1
        };
        if let Some((_, target)) = tokens.get(next_idx) {
            if target.trim_matches(['«', '»']) == "Mathlib" {
                lines.push(tokens[i].0);
            }
        }
    }
    lines
}

/// CB-1059: Flag blanket `import Mathlib` statements (prefer targeted `import Mathlib.<Module>`).
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn detect_cb1059_proof_imports_and_hygiene(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for path in walkdir_lean_files(project_path) {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        for line in find_blanket_mathlib_lines(&content) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1059".to_string(),
                file: path.display().to_string(),
                line,
                description:
                    "Blanket `import Mathlib` slows elaboration; use targeted `import Mathlib.<Module>`"
                        .to_string(),
                severity: Severity::Warning,
            });
        }
    }
    violations
}

fn entry_has_olean(entry: &fs::DirEntry, depth: usize, max_depth: usize) -> bool {
    let path = entry.path();
    if path.is_file() {
        return path.extension().and_then(|e| e.to_str()) == Some("olean");
    }
    path.is_dir() && dir_has_olean_file(&path, depth + 1, max_depth)
}

fn dir_has_olean_file(dir: &Path, depth: usize, max_depth: usize) -> bool {
    if depth > max_depth || !dir.is_dir() {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .any(|entry| entry_has_olean(&entry, depth, max_depth))
}

fn resolve_packages_dir(pkg: &LeanPackage) -> std::path::PathBuf {
    let default_dir = pkg.dir.join(".lake/packages");
    let Ok(text) = fs::read_to_string(pkg.dir.join("lake-manifest.json")) else {
        return default_dir;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
        return default_dir;
    };
    let Some(rel) = val.get("packagesDir").and_then(serde_json::Value::as_str) else {
        return default_dir;
    };
    let p = Path::new(rel);
    if p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return default_dir;
    }
    pkg.dir.join(p)
}

/// Fail-fast Mathlib cache guard for `--verify-lean`.
///
/// Returns `Some(error_message)` if the package depends on Mathlib and no
/// pre-built `.olean` cache exists under `<packagesDir>/mathlib/.lake/build`.
#[must_use]
pub fn check_mathlib_cache_guard(pkg: &LeanPackage) -> Option<String> {
    let uses_mathlib = pkg.lake_manifest_has_mathlib
        || pkg
            .requires
            .iter()
            .any(|r| r.eq_ignore_ascii_case("mathlib"));
    if !uses_mathlib {
        return None;
    }
    let cache_dir = resolve_packages_dir(pkg).join("mathlib/.lake/build");
    if dir_has_olean_file(&cache_dir, 0, 8) {
        return None;
    }
    let label = pkg.name.as_deref().unwrap_or("lean-package");
    Some(format!(
        "Mathlib cache missing for `{label}` (no .olean in {}); run `lake exe cache get` before `--verify-lean`",
        cache_dir.display()
    ))
}

fn lake_build_error(file: String, detail: String) -> CbPatternViolation {
    CbPatternViolation {
        pattern_id: "CB-1059-VERIFY".to_string(),
        file,
        line: 1,
        description: detail,
        severity: Severity::Error,
    }
}

fn format_lake_failure(out: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let detail = if !stderr.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    let snippet: String = detail.chars().take(200).collect();
    format!("`lake build` failed: {snippet}")
}

fn verify_lean_package(pkg: &LeanPackage) -> Option<CbPatternViolation> {
    let file = pkg.manifest_path.display().to_string();
    if let Some(msg) = check_mathlib_cache_guard(pkg) {
        return Some(lake_build_error(file, msg));
    }
    match Command::new("lake")
        .arg("build")
        .current_dir(&pkg.dir)
        .output()
    {
        Ok(out) if out.status.success() => None,
        Ok(out) => Some(lake_build_error(file, format_lake_failure(&out))),
        Err(e) => Some(lake_build_error(
            file,
            format!("Failed to invoke `lake build`: {e}"),
        )),
    }
}

/// Execute `lake build` per discovered Lean package when `--verify-lean` is passed,
/// guarded by [`check_mathlib_cache_guard`] so missing Mathlib caches fail fast.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub fn verify_lean_workspace(project_path: &Path) -> Vec<CbPatternViolation> {
    let ws = LeanWorkspace::discover(project_path);
    ws.packages.iter().filter_map(verify_lean_package).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn f_lean_05_cb1054_flags_missing_or_true_auto_implicit_and_passes_false() {
        let bad = TempDir::new().expect("tempdir");
        fs::write(
            bad.path().join("lakefile.toml"),
            "name = \"bad\"\n[leanOptions]\nautoImplicit = true\n",
        )
        .expect("write");
        let v = detect_cb1054_auto_implicit(bad.path());
        assert_eq!(
            v.len(),
            2,
            "must flag both autoImplicit and relaxedAutoImplicit: {v:?}"
        );
        assert!(v.iter().all(|x| x.pattern_id == "CB-1054"));

        let good = TempDir::new().expect("tempdir");
        fs::write(
            good.path().join("lakefile.toml"),
            "name = \"good\"\n[leanOptions]\nautoImplicit = false\nrelaxedAutoImplicit = false\n",
        )
        .expect("write");
        assert!(detect_cb1054_auto_implicit(good.path()).is_empty());
    }

    #[test]
    fn f_lean_06_cb1055_toolchain_and_manifest_pinning() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("lakefile.toml"), "name = \"pin\"\n").expect("write");
        assert_eq!(detect_cb1055_toolchain_and_manifest(dir.path()).len(), 2);

        fs::write(
            dir.path().join("lean-toolchain"),
            "leanprover/lean4:v4.16.0\n",
        )
        .expect("tc");
        fs::write(dir.path().join("lake-manifest.json"), "{}\n").expect("manifest");
        assert!(detect_cb1055_toolchain_and_manifest(dir.path()).is_empty());
    }

    #[test]
    fn f_lean_07_cb1056_reservoir_metadata_scoped_to_root_or_opt_in() {
        let embedded = TempDir::new().expect("tempdir");
        fs::create_dir_all(embedded.path().join("contracts/lean")).expect("mkdir");
        fs::write(
            embedded.path().join("contracts/lean/lakefile.toml"),
            "name = \"sub\"\n",
        )
        .expect("write");
        assert!(
            detect_cb1056_reservoir_metadata(embedded.path()).is_empty(),
            "embedded sub-package must not require Reservoir metadata without opt-in"
        );
        fs::write(
            embedded.path().join(".pmat.toml"),
            "[lean]\nreservoir = true\n",
        )
        .expect("opt-in");
        assert_eq!(detect_cb1056_reservoir_metadata(embedded.path()).len(), 4);

        let root = TempDir::new().expect("tempdir");
        fs::write(root.path().join("lakefile.toml"), "name = \"standalone\"\n").expect("write");
        assert_eq!(detect_cb1056_reservoir_metadata(root.path()).len(), 4);
    }

    #[test]
    fn f_lean_08_cb1057_lake_gitignore_hygiene() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("lakefile.toml"), "name = \"solo\"\n").expect("write");
        assert_eq!(detect_cb1057_lake_build_hygiene(dir.path()).len(), 1);

        fs::write(
            dir.path().join(".gitignore"),
            ".lake/\n!.lake/\ndocs/.lake/\n*.lake\n",
        )
        .expect("gi");
        assert_eq!(
            detect_cb1057_lake_build_hygiene(dir.path()).len(),
            1,
            "re-negation, subdir, and suffix patterns must not bypass CB-1057"
        );

        fs::write(dir.path().join(".gitignore"), "/**/.lake/\n").expect("gi");
        assert!(detect_cb1057_lake_build_hygiene(dir.path()).is_empty());

        for bad in [
            ".lake/\n!*/\n",
            ".lake/\n!**/\n",
            ".lake/\n!.*/\n",
            ".lake/\n!.lake*/\n",
            ".lake/*\n!**/build\n",
            ".lake/*\n!**/packages/\n",
        ] {
            fs::write(dir.path().join(".gitignore"), bad).expect("gi");
            assert_eq!(
                detect_cb1057_lake_build_hygiene(dir.path()).len(),
                1,
                "unignore pattern must trigger CB-1057: {bad:?}"
            );
        }
    }

    #[test]
    fn f_lean_09_cb1058_axioms_bijection_checks_axioms_lean() {
        let dir = TempDir::new().expect("tempdir");
        fs::create_dir_all(dir.path().join("Core")).expect("mkdir");
        fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"ax\"\n[[lean_lib]]\nname = \"Core\"\n",
        )
        .expect("write");
        fs::write(
            dir.path().join("Core/Extra.lean"),
            "axiom  myCustomAxiom.{u} : Prop\n\
             noncomputable axiom myNcAxiom : Nat\n\
             @[simp [foo]] axiom myAttrAxiom : Prop\n\
             def f := (1)axiom myTightAxiom : False\n",
        )
        .expect("write");
        assert_eq!(detect_cb1058_axioms_bijection(dir.path()).len(), 4);

        fs::write(
            dir.path().join("Core/Axioms.lean"),
            "-- myCustomAxiom myNcAxiom myAttrAxiom myTightAxiom\n\
             public import\n  Core.myCustomAxiom\n\
             import Init; import Core.myNcAxiom\n\
             open\n  Std\n  myAttrAxiom\n\
             namespace myTightAxiom\n#print axioms known\nend myTightAxiom\n",
        )
        .expect("write");
        assert_eq!(
            detect_cb1058_axioms_bijection(dir.path()).len(),
            4,
            "comments and header directives must not satisfy Axioms.lean bijection"
        );

        fs::write(
            dir.path().join("Core/Axioms.lean"),
            "open Core in #print axioms Core.myCustomAxiom\n\
             namespace Foo\n#print axioms myNcAxiom\nend\n\
             #print axioms myAttrAxiom\n#print axioms myTightAxiom\n",
        )
        .expect("write");
        assert!(detect_cb1058_axioms_bijection(dir.path()).is_empty());
    }

    #[test]
    fn f_lean_10_cb1059_blanket_mathlib_import_flagged() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join("lakefile.toml"), "name = \"imp\"\n").expect("write");
        fs::write(
            dir.path().join("Bad.lean"),
            "import Mathlib\nimport  Mathlib\npublic import Mathlib\nimport Init import «Mathlib»\nimport\n  Mathlib\nimport Mathlib.Data.Nat.Basic\n",
        )
        .expect("write");
        let v = detect_cb1059_proof_imports_and_hygiene(dir.path());
        assert_eq!(v.len(), 5);
        assert_eq!(v[0].line, 1);
    }

    #[test]
    fn f_lean_11_verify_lean_mathlib_cache_guard_fails_fast() {
        let dir = TempDir::new().expect("tempdir");
        fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"ml\"\n[[require]]\nname = \"mathlib\"\n",
        )
        .expect("write");
        fs::write(
            dir.path().join("lake-manifest.json"),
            r#"{"packages":[{"name":"mathlib"}]}"#,
        )
        .expect("write");

        let v = verify_lean_workspace(dir.path());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].pattern_id, "CB-1059-VERIFY");
        assert!(
            v[0].description.contains("lake exe cache get"),
            "must fail fast with actionable cache message, got: {}",
            v[0].description
        );

        let cache = dir
            .path()
            .join(".lake/packages/mathlib/.lake/build/lib/lean/Mathlib/Data/Nat");
        fs::create_dir_all(&cache).expect("mkdir");
        fs::write(cache.join("Basic.olean"), b"stub").expect("olean");
        let ws = LeanWorkspace::discover(dir.path());
        assert!(check_mathlib_cache_guard(&ws.packages[0]).is_none());
    }
}
