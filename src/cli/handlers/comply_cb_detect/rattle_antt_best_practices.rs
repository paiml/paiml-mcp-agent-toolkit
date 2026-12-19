#![cfg_attr(coverage_nightly, coverage(off))]
//! CB-1060 Series: Rattle (`.rt`) & AnTT (`.antt`) Best Practices Detection (#2561)
//!
//! Consumes the shared byte-range mask lexers (`antt_lexer`, `rattle_lexer`):
//! - `CB-1060`: AnTT proof holes (`?`, `?name`, `?_`, `{! ... !}`) — Error (Info in test/fixture dirs)
//! - `CB-1061`: AnTT `axiom` declarations cross-checked against nearest-ancestor `antt-project.json`
//! - `CB-1062`: Rattle Bazel proof bypasses in `BUILD`/`BUILD.bazel` (`proved = False`, non-empty `unproved`/`unproved_tests`/`axioms`)
//! - `CB-1063`: Unaudited FFI / assembly axioms in `.rt` (`extern { ... }` blocks, `asm fn`)
//! - `CB-1065`: `todo!()`/`unimplemented!()` unconditionally, and `panic!()` without `panics_only_if`
//! - `CB-1066`: Non-empty `"native-extensions"` in `antt-project.json`

use super::types::*;
use crate::services::languages::antt_lexer::{lex_antt_mask, MaskKind};
use crate::services::languages::rattle_lexer::{is_rattle_project, lex_rattle_mask};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".claude",
    "node_modules",
    "target",
    ".pmat",
    "build",
    "third_party",
    "third-party",
    "vendor",
];

fn should_skip_dir(name: &str) -> bool {
    SKIP_DIRS.contains(&name) || name.starts_with("bazel-")
}

fn load_bazelignore(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join(".bazelignore"))
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| l.trim_end_matches('/').to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn walk_files_with_ext(dir: &Path, root: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !should_skip_dir(name) {
                walk_files_with_ext(&path, root, exts, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| exts.contains(&e))
        {
            out.push(path);
        }
    }
}

fn is_ignored_rel(rel: &str, ignored: &[String]) -> bool {
    ignored
        .iter()
        .any(|ig| rel == ig || rel.starts_with(&format!("{ig}/")))
}

fn walk_named_files(
    dir: &Path,
    root: &Path,
    names: &[&str],
    ignored: &[String],
    out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .ok()
            .and_then(|p| p.to_str())
            .unwrap_or("");
        if is_ignored_rel(rel, ignored) {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() && !should_skip_dir(name) {
            walk_named_files(&path, root, names, ignored, out);
        } else if path.is_file() && names.contains(&name) {
            out.push(path);
        }
    }
}

/// Walk directory for `.antt` files.
pub fn walkdir_antt_files(project_path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    walk_files_with_ext(project_path, project_path, &["antt"], &mut files);
    files
}

/// Walk directory for `.rt` files (only when `is_rattle_project` passes content sniff).
pub fn walkdir_rattle_files(project_path: &Path) -> Vec<PathBuf> {
    if !is_rattle_project(project_path) {
        return Vec::new();
    }
    let mut files = Vec::new();
    walk_files_with_ext(project_path, project_path, &["rt"], &mut files);
    files
}

/// True if `project_path` contains `.antt` files or passes the Rattle content sniff.
pub fn has_rattle_or_antt_project(project_path: &Path) -> bool {
    !walkdir_antt_files(project_path).is_empty() || is_rattle_project(project_path)
}

fn byte_to_line(src: &str, byte_idx: usize) -> usize {
    src[..byte_idx.min(src.len())]
        .bytes()
        .filter(|&b| b == b'\n')
        .count()
        + 1
}

fn is_test_or_fixture_path(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_lowercase();
        s.starts_with("test") || s.starts_with("fixture")
    })
}

fn rel_display(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// CB-1060: Detect AnTT proof holes (`?`, `?name`, `?_`, `{! ... !}`).
pub fn detect_cb1060_antt_holes(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for path in walkdir_antt_files(project_path) {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let severity = if is_test_or_fixture_path(&path) {
            Severity::Info
        } else {
            Severity::Error
        };
        let rel = rel_display(&path, project_path);
        for span in lex_antt_mask(&src) {
            if span.kind == MaskKind::Hole {
                let line = byte_to_line(&src, span.start);
                let snippet = src[span.start..span.end]
                    .lines()
                    .next()
                    .unwrap_or("?")
                    .trim();
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1060".to_string(),
                    file: rel.clone(),
                    line,
                    description: format!("AnTT proof hole `{snippet}` in .antt file"),
                    severity,
                });
            }
        }
    }
    violations
}

enum ProjectJsonAllowlist {
    NoneFound,
    Parsed(PathBuf, HashSet<String>),
    Malformed(PathBuf, String),
}

fn find_nearest_antt_project_json(file: &Path, root: &Path) -> Option<PathBuf> {
    let mut cur = file.parent()?;
    loop {
        let cand = cur.join("antt-project.json");
        if cand.is_file() {
            return Some(cand);
        }
        if cur == root {
            break;
        }
        cur = cur.parent()?;
    }
    let root_cand = root.join("antt-project.json");
    root_cand.is_file().then_some(root_cand)
}

fn load_axiom_allowlist(file: &Path, root: &Path) -> ProjectJsonAllowlist {
    let Some(cfg) = find_nearest_antt_project_json(file, root) else {
        return ProjectJsonAllowlist::NoneFound;
    };
    let Ok(raw) = fs::read_to_string(&cfg) else {
        return ProjectJsonAllowlist::Malformed(cfg, "unreadable".to_string());
    };
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(val) => {
            let set = val
                .get("axioms")
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            ProjectJsonAllowlist::Parsed(cfg, set)
        }
        Err(e) => ProjectJsonAllowlist::Malformed(cfg, e.to_string()),
    }
}

fn antt_code_only_lines(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for span in lex_antt_mask(src) {
        let slice = &src[span.start..span.end];
        if span.kind == MaskKind::Code {
            out.push_str(slice);
        } else {
            out.extend(slice.chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        }
    }
    out
}

fn axiom_name_on_line(line: &str) -> Option<String> {
    let mut tokens = line.split_whitespace();
    tokens.find(|&t| t == "axiom")?;
    let mut next = tokens.next().unwrap_or("");
    if next == "pub" {
        next = tokens.next().unwrap_or("");
    }
    let name = next.trim_end_matches(':');
    (!name.is_empty()).then(|| name.to_string())
}

fn extract_antt_axiom_names(src: &str) -> Vec<(usize, String)> {
    antt_code_only_lines(src)
        .lines()
        .enumerate()
        .filter_map(|(idx, line)| axiom_name_on_line(line).map(|n| (idx + 1, n)))
        .collect()
}

/// CB-1061: Detect AnTT `axiom` declarations, cross-checked against nearest `antt-project.json`.
pub fn detect_cb1061_antt_axioms(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    let mut reported_malformed: HashSet<PathBuf> = HashSet::new();
    for path in walkdir_antt_files(project_path) {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = rel_display(&path, project_path);
        let allowlist = match load_axiom_allowlist(&path, project_path) {
            ProjectJsonAllowlist::NoneFound => HashSet::new(),
            ProjectJsonAllowlist::Parsed(_, set) => set,
            ProjectJsonAllowlist::Malformed(cfg, err) => {
                if reported_malformed.insert(cfg.clone()) {
                    violations.push(CbPatternViolation {
                        pattern_id: "CB-1061".to_string(),
                        file: rel_display(&cfg, project_path),
                        line: 1,
                        description: format!(
                            "Malformed antt-project.json ({err}); failing closed with empty axiom allowlist"
                        ),
                        severity: Severity::Warning,
                    });
                }
                HashSet::new()
            }
        };
        for (line, name) in extract_antt_axiom_names(&src) {
            let allowed = allowlist
                .iter()
                .any(|entry| entry == &name || entry.rsplit('.').next() == Some(name.as_str()));
            if !allowed {
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1061".to_string(),
                    file: rel.clone(),
                    line,
                    description: format!(
                        "AnTT axiom `{name}` not listed in antt-project.json allowlist"
                    ),
                    severity: Severity::Warning,
                });
            }
        }
    }
    violations
}

fn consume_triple_quote(src: &str, mut i: usize, delim: &[u8], out: &mut String) -> usize {
    let bytes = src.as_bytes();
    out.push_str("   ");
    i += 3;
    while i < bytes.len() {
        if bytes[i..].starts_with(delim) {
            out.push_str("   ");
            return i + 3;
        }
        let ch = src[i..].chars().next().unwrap_or(' ');
        out.push(if ch == '\n' { '\n' } else { ' ' });
        i += ch.len_utf8();
    }
    i
}

/// Strip Starlark `#` comments and triple-quoted strings while preserving newlines.
fn strip_starlark_comments_and_triples(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"\"\"\"") || bytes[i..].starts_with(b"'''") {
            let delim = &bytes[i..i + 3];
            i = consume_triple_quote(src, i, delim, &mut out);
        } else if bytes[i] == b'#' {
            i += src[i..].find('\n').unwrap_or(bytes.len() - i);
        } else {
            let ch = src[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn parse_alias_binding(part: &str) -> Option<String> {
    let (lhs, rhs) = part.split_once('=')?;
    let rhs_clean = rhs
        .trim()
        .trim_end_matches(')')
        .trim()
        .trim_matches('"')
        .trim_matches('\'');
    if !matches!(
        rhs_clean,
        "rattle_library" | "rattle_binary" | "rattle_logic"
    ) {
        return None;
    }
    let alias = lhs.trim();
    (!alias.is_empty() && alias.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .then(|| alias.to_string())
}

fn collect_rattle_rule_aliases(cleaned: &str) -> HashSet<String> {
    let mut names: HashSet<String> = ["rattle_library", "rattle_binary", "rattle_logic"]
        .into_iter()
        .map(String::from)
        .collect();
    for line in cleaned.lines() {
        for part in line.split(',') {
            if let Some(alias) = parse_alias_binding(part) {
                names.insert(alias);
            }
        }
    }
    names
}

fn non_empty_starlark_list_attr(body: &str, attr: &str) -> bool {
    for (idx, _) in body.match_indices(attr) {
        let rest = body[idx + attr.len()..].trim_start();
        let Some(after_eq) = rest.strip_prefix('=') else {
            continue;
        };
        let after_eq = after_eq.trim_start();
        if let Some(after_bracket) = after_eq.strip_prefix('[') {
            if let Some(close) = after_bracket.find(']') {
                if !after_bracket[..close].trim().is_empty() {
                    return true;
                }
            }
        }
    }
    false
}

fn find_paren_block_end(after: &str) -> usize {
    let mut depth = 1usize;
    for (off, ch) in after.char_indices() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                return off;
            }
        }
    }
    after.len()
}

fn check_rattle_rule_call(
    alias: &str,
    body: &str,
    rel: &str,
    line: usize,
    violations: &mut Vec<CbPatternViolation>,
) {
    if let Some(p_idx) = body.find("proved") {
        let after_p = body[p_idx + "proved".len()..].trim_start();
        if let Some(val) = after_p.strip_prefix('=').map(str::trim_start) {
            let desc = if val.starts_with("False") {
                Some(format!("Rattle rule `{alias}` sets `proved = False`"))
            } else if !val.starts_with("True") {
                Some(format!(
                    "Rattle rule `{alias}` has unresolved `proved` expression (fail-closed)"
                ))
            } else {
                None
            };
            if let Some(description) = desc {
                violations.push(CbPatternViolation {
                    pattern_id: "CB-1062".to_string(),
                    file: rel.to_string(),
                    line,
                    description,
                    severity: Severity::Error,
                });
            }
        }
    }
    for attr in ["unproved", "unproved_tests", "axioms"] {
        if non_empty_starlark_list_attr(body, attr) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1062".to_string(),
                file: rel.to_string(),
                line,
                description: format!("Rattle rule `{alias}` has non-empty `{attr} = [...]`"),
                severity: Severity::Error,
            });
        }
    }
}

/// CB-1062: Detect Rattle Bazel proof bypasses in `BUILD` / `BUILD.bazel`.
pub fn detect_cb1062_bazel_proof_bypasses(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    let ignored = load_bazelignore(project_path);
    let mut build_files = Vec::new();
    walk_named_files(
        project_path,
        project_path,
        &["BUILD", "BUILD.bazel"],
        &ignored,
        &mut build_files,
    );
    for path in build_files {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let cleaned = strip_starlark_comments_and_triples(&raw);
        let aliases = collect_rattle_rule_aliases(&cleaned);
        let rel = rel_display(&path, project_path);
        for alias in &aliases {
            let needle = format!("{alias}(");
            for (pos, _) in cleaned.match_indices(&needle) {
                let line = byte_to_line(&cleaned, pos);
                let after = &cleaned[pos + needle.len()..];
                let end = find_paren_block_end(after);
                check_rattle_rule_call(alias, &after[..end], &rel, line, &mut violations);
            }
        }
    }
    violations
}

fn masked_rattle_code_preserving_lines(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for span in lex_rattle_mask(src) {
        let slice = &src[span.start..span.end];
        if span.kind == MaskKind::Code {
            out.push_str(slice);
        } else {
            for ch in slice.chars() {
                out.push(if ch == '\n' { '\n' } else { ' ' });
            }
        }
    }
    out
}

fn scan_rattle_ffi_line(
    line: &str,
    rel: &str,
    line_num: usize,
    violations: &mut Vec<CbPatternViolation>,
) {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    for (ti, &tok) in tokens.iter().enumerate() {
        let next = tokens.get(ti + 1).copied().unwrap_or("");
        if tok == "extern" && (next == "{" || next.starts_with('{')) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1063".to_string(),
                file: rel.to_string(),
                line: line_num,
                description: "Unaudited Rattle FFI `extern { ... }` block (contracts are axioms)"
                    .to_string(),
                severity: Severity::Warning,
            });
        } else if tok == "asm" && (next == "fn" || next.starts_with("fn(")) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1063".to_string(),
                file: rel.to_string(),
                line: line_num,
                description: "Rattle `asm fn` introduces processor-specific trust assumption"
                    .to_string(),
                severity: Severity::Warning,
            });
        }
    }
}

/// CB-1063: Detect unaudited FFI declaration blocks (`extern { ... }`) and `asm fn` in `.rt`.
pub fn detect_cb1063_rattle_ffi_axioms(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for path in walkdir_rattle_files(project_path) {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let code = masked_rattle_code_preserving_lines(&src);
        let rel = rel_display(&path, project_path);
        for (idx, line) in code.lines().enumerate() {
            scan_rattle_ffi_line(line, &rel, idx + 1, &mut violations);
        }
    }
    violations
}

fn scan_rattle_panic_line(
    line: &str,
    rel: &str,
    line_num: usize,
    fn_has_panics_only_if: &mut bool,
    violations: &mut Vec<CbPatternViolation>,
) {
    if line.contains("fn ") {
        *fn_has_panics_only_if = line.contains("panics_only_if");
    } else if line.contains("panics_only_if") {
        *fn_has_panics_only_if = true;
    }
    for mac in ["todo!(", "unimplemented!("] {
        if line.contains(mac) {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1065".to_string(),
                file: rel.to_string(),
                line: line_num,
                description: format!("Rattle `{mac})` escape hatch in source"),
                severity: Severity::Warning,
            });
        }
    }
    if line.contains("panic!(") && !*fn_has_panics_only_if {
        violations.push(CbPatternViolation {
            pattern_id: "CB-1065".to_string(),
            file: rel.to_string(),
            line: line_num,
            description: "Rattle `panic!()` without enclosing `panics_only_if` contract"
                .to_string(),
            severity: Severity::Warning,
        });
    }
}

/// CB-1065: Detect `todo!()`/`unimplemented!()` unconditionally and `panic!()` without `panics_only_if` in `.rt`.
pub fn detect_cb1065_rattle_panic_escapes(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    for path in walkdir_rattle_files(project_path) {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let code = masked_rattle_code_preserving_lines(&src);
        let rel = rel_display(&path, project_path);
        let mut fn_has_panics_only_if = false;
        for (idx, line) in code.lines().enumerate() {
            scan_rattle_panic_line(
                line,
                &rel,
                idx + 1,
                &mut fn_has_panics_only_if,
                &mut violations,
            );
        }
    }
    violations
}

/// CB-1066: Detect non-empty `"native-extensions"` in `antt-project.json`.
pub fn detect_cb1066_antt_native_extensions(project_path: &Path) -> Vec<CbPatternViolation> {
    let mut violations = Vec::new();
    let ignored = load_bazelignore(project_path);
    let mut configs = Vec::new();
    walk_named_files(
        project_path,
        project_path,
        &["antt-project.json"],
        &ignored,
        &mut configs,
    );
    for cfg in configs {
        let Ok(raw) = fs::read_to_string(&cfg) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let count = val
            .get("native-extensions")
            .and_then(|v| v.as_array())
            .map_or(0, Vec::len);
        if count > 0 {
            violations.push(CbPatternViolation {
                pattern_id: "CB-1066".to_string(),
                file: rel_display(&cfg, project_path),
                line: 1,
                description: format!(
                    "antt-project.json declares {count} native-extension(s) (soundness/execution boundary)"
                ),
                severity: Severity::Warning,
            });
        }
    }
    violations
}

/// Also surface Trojan Source bidi control characters across `.rt` and `.antt` via shared lexers.
pub fn detect_rattle_antt_bidi_map(project_path: &Path) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for path in walkdir_antt_files(project_path) {
        if let Ok(src) = fs::read_to_string(&path) {
            let n = lex_antt_mask(&src)
                .into_iter()
                .filter(|s| s.kind == MaskKind::Bidi)
                .count();
            if n > 0 {
                counts.insert(rel_display(&path, project_path), n);
            }
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_cb1060_mutation_hole_and_clean() {
        let dir = TempDir::new().unwrap();
        let f = dir.path().join("src/Lib.antt");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, "f : ℕ → ℕ\nf x = ?todo\n").unwrap();
        let bad = detect_cb1060_antt_holes(dir.path());
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].severity, Severity::Error);
        // Clean restoration (comments & identifier ? must not trigger)
        fs::write(&f, "-- ?comment\nget_elem? : ℕ → ℕ\nget_elem? x = x\n").unwrap();
        assert!(detect_cb1060_antt_holes(dir.path()).is_empty());
    }

    #[test]
    fn test_cb1061_axiom_allowlist_and_fail_closed() {
        let dir = TempDir::new().unwrap();
        let f = dir.path().join("src/Lib.antt");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, "axiom my_ax : Type\n").unwrap();
        assert_eq!(detect_cb1061_antt_axioms(dir.path()).len(), 1);
        // Allowlist suppresses
        fs::write(
            dir.path().join("antt-project.json"),
            r#"{"name":"demo","axioms":["Lib.my_ax"]}"#,
        )
        .unwrap();
        assert!(detect_cb1061_antt_axioms(dir.path()).is_empty());
        // Malformed JSON fails closed
        fs::write(dir.path().join("antt-project.json"), "{broken").unwrap();
        let res = detect_cb1061_antt_axioms(dir.path());
        assert_eq!(res.len(), 2);
    }

    #[test]
    fn test_cb1062_bazel_bypasses_and_aliases_and_comments() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("BUILD.bazel"),
            r#"
load("@rattle//bazel:rules.bzl", rlib = "rattle_library")
# rattle_library(name = "commented", proved = False)
rlib(
    name = "bad",
    proved = False,
    unproved = ["foo"],
    axioms = ["bar"],
    doc = """proved = False""",
)
rattle_library(name = "clean", proved = True, unproved = [])
"#,
        )
        .unwrap();
        let v = detect_cb1062_bazel_proof_bypasses(dir.path());
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|x| x.severity == Severity::Error));
    }

    #[test]
    fn test_cb1063_cb1065_rattle_ffi_and_panics() {
        let dir = TempDir::new().unwrap();
        let f = dir.path().join("src/lib.rt");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(
            &f,
            r#"
extern "C" { fn raw_c(); }
extern "C" fn verified_abi() requires { ⊤ } { }
asm fn raw_asm() {}
fn bad() requires { ⊤ } { todo!(); panic!("boom"); }
fn ok() panics_only_if { ⊤ } { panic!("allowed"); }
"#,
        )
        .unwrap();
        let ffi = detect_cb1063_rattle_ffi_axioms(dir.path());
        assert_eq!(ffi.len(), 2); // extern block + asm fn, NOT verified_abi
        let panics = detect_cb1065_rattle_panic_escapes(dir.path());
        assert_eq!(panics.len(), 2); // todo! + bad()'s panic!, NOT ok()'s panic!
    }

    #[test]
    fn test_cb1066_native_extensions() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("antt-project.json"),
            r#"{"name":"x","native-extensions":["ext.so"]}"#,
        )
        .unwrap();
        assert_eq!(detect_cb1066_antt_native_extensions(dir.path()).len(), 1);
        fs::write(
            dir.path().join("antt-project.json"),
            r#"{"name":"x","native-extensions":[]}"#,
        )
        .unwrap();
        assert!(detect_cb1066_antt_native_extensions(dir.path()).is_empty());
    }
}
